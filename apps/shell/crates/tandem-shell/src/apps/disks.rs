//! Built-in TandemOS `磁盘工具` (`disks`) native GPUI application.

use crate::apps::common::{
    app_shell_layout, close_builtin_window, format_bytes, open_standard_window, surface_card,
};
use crate::state::{ShellStore, open_files_window};
use gpui::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, Stateful, Window, WindowHandle, div, prelude::*, px, rgba,
};
use std::{path::PathBuf, time::Duration};
use tandem_core::{
    apps::disks::{
        self as disks_core, DirUsageEntry, DiskInfo, DriveKind, PartitionInfo, StorageInventory,
    },
    catalog, files,
    theme::ThemeTokens,
};

const SIDEBAR_WIDTH: f32 = 192.0;
const WINDOW_WIDTH: f32 = 980.0;
const WINDOW_HEIGHT: f32 = 620.0;
const PARTITION_BAR_HEIGHT: f32 = 42.0;
const MIN_UNALLOCATED_BYTES: u64 = 64 * 1024 * 1024;
const SPACE_SCAN_MAX_DEPTH: usize = 4;
const SPACE_RADAR_TOP_LIMIT: usize = 25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InspectorMode {
    Drive,
    SpaceAnalysis,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SelectedSegment {
    Partition(String),
    Unallocated,
}

#[derive(Clone, Debug)]
struct NoticeBanner {
    text: String,
    is_error: bool,
}

#[derive(Clone, Debug)]
struct MapSegment {
    target: SelectedSegment,
    block_title: String,
    block_sub: String,
    legend_label: String,
    size_bytes: u64,
    weight: f32,
    color: u32,
    used_fraction: Option<f32>,
    is_unallocated: bool,
}

pub struct DisksApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    mode: InspectorMode,
    selected_disk_kname: Option<String>,
    selected_segment: Option<SelectedSegment>,
    focus_volume_header: bool,
    inventory: StorageInventory,
    loading_inventory: bool,
    busy_action: Option<String>,
    notice: Option<NoticeBanner>,
    home_root: PathBuf,
    space_entries: Vec<DirUsageEntry>,
    space_scanning: bool,
    space_scanned_once: bool,
    space_scan_generation: u64,
}

impl DisksApp {
    pub fn new(store: Entity<ShellStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let mut app = Self {
            store,
            focus_handle,
            mode: InspectorMode::Drive,
            selected_disk_kname: None,
            selected_segment: None,
            focus_volume_header: false,
            inventory: StorageInventory::default(),
            loading_inventory: true,
            busy_action: None,
            notice: None,
            home_root: files::home_dir(),
            space_entries: Vec::new(),
            space_scanning: false,
            space_scanned_once: false,
            space_scan_generation: 0,
        };
        app.refresh_inventory(cx);
        app.start_periodic_refresh(cx);
        app
    }

    fn sync_selection(&mut self) {
        if self.inventory.disks.is_empty() {
            self.selected_disk_kname = None;
            self.selected_segment = None;
            self.focus_volume_header = false;
            return;
        }

        let disk_valid = self
            .selected_disk_kname
            .as_deref()
            .is_some_and(|k| self.inventory.find_disk(k).is_some());
        if !disk_valid {
            self.selected_disk_kname = Some(self.inventory.disks[0].kname.clone());
            self.selected_segment = None;
            self.focus_volume_header = false;
        }

        let Some(disk_kname) = self.selected_disk_kname.as_deref() else {
            return;
        };
        let Some(disk) = self.inventory.find_disk(disk_kname) else {
            return;
        };

        let volumes = disk.effective_volumes();
        let free_bytes = disk_unallocated_bytes(disk, &volumes);
        let has_unallocated = volumes.is_empty() || free_bytes >= MIN_UNALLOCATED_BYTES;

        let seg_valid = match &self.selected_segment {
            Some(SelectedSegment::Partition(pk)) => volumes.iter().any(|v| &v.kname == pk),
            Some(SelectedSegment::Unallocated) => has_unallocated,
            None => false,
        };

        if !seg_valid {
            self.selected_segment = Some(default_segment_for_disk(&volumes));
            self.focus_volume_header = false;
        }
    }

    fn select_disk(&mut self, disk_kname: String, cx: &mut Context<Self>) {
        self.mode = InspectorMode::Drive;
        if self.selected_disk_kname.as_deref() != Some(disk_kname.as_str()) {
            self.selected_disk_kname = Some(disk_kname);
            self.selected_segment = None;
        }
        self.focus_volume_header = false;
        self.sync_selection();
        cx.notify();
    }

    fn select_partition(
        &mut self,
        disk_kname: String,
        part_kname: String,
        cx: &mut Context<Self>,
    ) {
        self.mode = InspectorMode::Drive;
        self.selected_disk_kname = Some(disk_kname);
        self.selected_segment = Some(SelectedSegment::Partition(part_kname));
        self.focus_volume_header = true;
        self.sync_selection();
        cx.notify();
    }

    fn cycle_selected_segment(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.mode != InspectorMode::Drive {
            return;
        }
        let Some(disk) = self.active_disk() else {
            return;
        };
        let segments = build_partition_segments(&disk);
        if segments.len() <= 1 {
            return;
        }
        let current_idx = segments
            .iter()
            .position(|s| Some(&s.target) == self.selected_segment.as_ref())
            .unwrap_or(0);
        let next_idx = if forward {
            (current_idx + 1) % segments.len()
        } else {
            (current_idx + segments.len() - 1) % segments.len()
        };
        self.selected_segment = Some(segments[next_idx].target.clone());
        self.focus_volume_header = true;
        cx.notify();
    }

    fn active_disk(&self) -> Option<DiskInfo> {
        self.selected_disk_kname
            .as_deref()
            .and_then(|k| self.inventory.find_disk(k))
            .or_else(|| self.inventory.disks.first())
            .cloned()
    }

    fn refresh_inventory(&mut self, cx: &mut Context<Self>) {
        self.loading_inventory = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { disks_core::read_storage_inventory() })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.loading_inventory = false;
                match result {
                    Ok(inv) => {
                        app.inventory = inv;
                        app.sync_selection();
                    }
                    Err(err) => {
                        app.notice = Some(NoticeBanner {
                            text: err,
                            is_error: true,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_periodic_refresh(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(8))
                    .await;
                let Ok(skip) = this.update(cx, |app, _| {
                    app.busy_action.is_some() || app.loading_inventory
                }) else {
                    break;
                };
                if skip {
                    continue;
                }
                let result = cx
                    .background_executor()
                    .spawn(async move { disks_core::read_storage_inventory() })
                    .await;
                let alive = this
                    .update(cx, |app, cx| {
                        if app.busy_action.is_none()
                            && let Ok(inv) = result
                        {
                            app.inventory = inv;
                            app.sync_selection();
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    fn trigger_space_scan(&mut self, cx: &mut Context<Self>) {
        self.space_scan_generation = self.space_scan_generation.wrapping_add(1);
        let scan_gen = self.space_scan_generation;
        let root = self.home_root.clone();
        self.space_scanning = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let entries = cx
                .background_executor()
                .spawn(async move {
                    disks_core::analyze_directory_usage(&root, SPACE_SCAN_MAX_DEPTH)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.space_scan_generation == scan_gen {
                    app.space_entries = entries;
                    app.space_scanning = false;
                    app.space_scanned_once = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn run_mount_action(&mut self, kname: String, mount: bool, cx: &mut Context<Self>) {
        if self.busy_action.is_some() {
            return;
        }
        let label = if mount {
            format!("正在装载 /dev/{kname}…")
        } else {
            format!("正在卸载 /dev/{kname}…")
        };
        self.busy_action = Some(label);
        self.notice = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let op_result = cx
                .background_executor()
                .spawn(async move {
                    if mount {
                        disks_core::mount_device(&kname)
                    } else {
                        disks_core::unmount_device(&kname)
                    }
                })
                .await;
            let inv_result = cx
                .background_executor()
                .spawn(async move { disks_core::read_storage_inventory() })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.busy_action = None;
                if let Ok(inv) = inv_result {
                    app.inventory = inv;
                    app.sync_selection();
                }
                app.notice = Some(match op_result {
                    Ok(msg) => NoticeBanner {
                        text: msg,
                        is_error: false,
                    },
                    Err(err) => NoticeBanner {
                        text: err,
                        is_error: true,
                    },
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn run_eject_disk(&mut self, disk: DiskInfo, cx: &mut Context<Self>) {
        if self.busy_action.is_some() {
            return;
        }
        self.busy_action = Some(format!("正在推出 {}…", disk.model));
        self.notice = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let op_result = cx
                .background_executor()
                .spawn(async move { disks_core::safely_eject_disk(&disk) })
                .await;
            let inv_result = cx
                .background_executor()
                .spawn(async move { disks_core::read_storage_inventory() })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.busy_action = None;
                if let Ok(inv) = inv_result {
                    app.inventory = inv;
                }
                app.sync_selection();
                app.notice = Some(match op_result {
                    Ok(msg) => NoticeBanner {
                        text: msg,
                        is_error: false,
                    },
                    Err(err) => NoticeBanner {
                        text: err,
                        is_error: true,
                    },
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn switch_to_space_analysis(&mut self, cx: &mut Context<Self>) {
        self.mode = InspectorMode::SpaceAnalysis;
        if !self.space_scanned_once && !self.space_scanning {
            self.trigger_space_scan(cx);
        } else {
            cx.notify();
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.control
            && (key.eq_ignore_ascii_case("w") || key.eq_ignore_ascii_case("q"))
        {
            close_builtin_window(&self.store, catalog::DISKS_ID, window, cx);
            return;
        }
        if (ev.keystroke.modifiers.control && key.eq_ignore_ascii_case("r")) || key == "f5" {
            if self.mode == InspectorMode::SpaceAnalysis {
                self.trigger_space_scan(cx);
            } else {
                self.refresh_inventory(cx);
            }
            return;
        }
        if !ev.keystroke.modifiers.control && !ev.keystroke.modifiers.alt {
            if key == "left" {
                self.cycle_selected_segment(false, cx);
                return;
            }
            if key == "right" {
                self.cycle_selected_segment(true, cx);
                return;
            }
        }
        if key == "escape" && self.notice.is_some() {
            self.notice = None;
            cx.notify();
        }
    }

    fn render_sidebar(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let internal_disks: Vec<DiskInfo> = self
            .inventory
            .disks
            .iter()
            .filter(|d| d.kind == DriveKind::Internal)
            .cloned()
            .collect();
        let external_disks: Vec<DiskInfo> = self
            .inventory
            .disks
            .iter()
            .filter(|d| d.kind != DriveKind::Internal)
            .cloned()
            .collect();

        let active_disk_kname = if self.mode == InspectorMode::Drive {
            self.active_disk().map(|d| d.kname)
        } else {
            None
        };

        let mut int_part_seq = 0_usize;
        let internal_nodes: Vec<AnyElement> = internal_disks
            .iter()
            .enumerate()
            .map(|(d_idx, disk)| {
                self.render_tree_drive_node(
                    "disks-int-drive",
                    "disks-int-part",
                    d_idx,
                    &mut int_part_seq,
                    disk,
                    active_disk_kname.as_deref(),
                    tokens,
                    cx,
                )
            })
            .collect();

        let mut ext_part_seq = 0_usize;
        let external_nodes: Vec<AnyElement> = external_disks
            .iter()
            .enumerate()
            .map(|(d_idx, disk)| {
                self.render_tree_drive_node(
                    "disks-ext-drive",
                    "disks-ext-part",
                    d_idx,
                    &mut ext_part_seq,
                    disk,
                    active_disk_kname.as_deref(),
                    tokens,
                    cx,
                )
            })
            .collect();

        let analysis_active = self.mode == InspectorMode::SpaceAnalysis;
        let nav_bg = if analysis_active {
            tokens.accent_fill
        } else {
            0x00000000
        };
        let nav_fg = if analysis_active {
            tokens.accent_text
        } else {
            tokens.text_primary
        };
        let hover = tokens.pill_hover_bg;

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .id("disks-tree-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(sidebar_section_header("内置", tokens))
                    .children(internal_nodes.is_empty().then(|| {
                        sidebar_empty_hint(
                            if self.loading_inventory {
                                "正在加载…"
                            } else {
                                "无内置磁盘"
                            },
                            tokens,
                        )
                    }))
                    .children(internal_nodes)
                    .child(
                        div()
                            .mt(px(10.0))
                            .child(sidebar_section_header("外接", tokens)),
                    )
                    .children(
                        external_nodes
                            .is_empty()
                            .then(|| sidebar_empty_hint("无外接设备", tokens)),
                    )
                    .children(external_nodes),
            )
            .child(
                div()
                    .pt(px(6.0))
                    .border_t_1()
                    .border_color(rgba(tokens.hairline))
                    .child(
                        div()
                            .id("disks-nav-storage")
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(7.0))
                            .bg(rgba(nav_bg))
                            .when(!analysis_active, |el| {
                                el.hover(move |s| s.bg(rgba(hover)))
                            })
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_weight(if analysis_active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(rgba(nav_fg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.switch_to_space_analysis(cx);
                            }))
                            .child("存储空间分析"),
                    ),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_tree_drive_node(
        &self,
        drive_id_prefix: &'static str,
        part_id_prefix: &'static str,
        drive_idx: usize,
        part_seq: &mut usize,
        disk: &DiskInfo,
        active_disk_kname: Option<&str>,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_drive_active = active_disk_kname == Some(disk.kname.as_str());
        let is_drive_row_selected = is_drive_active && !self.focus_volume_header;
        let volumes = disk.effective_volumes();

        let drive_bg = if is_drive_row_selected {
            tokens.accent_fill
        } else {
            0x00000000
        };
        let drive_fg = if is_drive_row_selected {
            tokens.accent_text
        } else {
            tokens.text_primary
        };
        let size_fg = if is_drive_row_selected {
            tokens.accent_text
        } else {
            tokens.text_muted
        };
        let hover = tokens.pill_hover_bg;
        let disk_kname_for_drive = disk.kname.clone();

        let child_rows: Vec<AnyElement> = volumes
            .into_iter()
            .enumerate()
            .map(|(v_idx, part)| {
                let seq_id = *part_seq;
                *part_seq += 1;

                let jewel = partition_jewel_color(&part, v_idx);
                let is_part_selected = is_drive_active
                    && self.focus_volume_header
                    && matches!(
                        &self.selected_segment,
                        Some(SelectedSegment::Partition(pk)) if *pk == part.kname
                    );
                let row_bg = if is_part_selected {
                    tokens.accent_fill
                } else {
                    0x00000000
                };
                let row_fg = if is_part_selected {
                    tokens.accent_text
                } else {
                    tokens.text_secondary
                };

                let vol_name = truncate_chars(&sidebar_volume_name(&part), 16);
                let p_disk_kname = disk.kname.clone();
                let p_kname = part.kname.clone();

                div()
                    .id((part_id_prefix, seq_id))
                    .pl(px(18.0))
                    .pr(px(8.0))
                    .py(px(4.5))
                    .rounded(px(6.5))
                    .bg(rgba(row_bg))
                    .when(!is_part_selected, |el| {
                        el.hover(move |s| s.bg(rgba(hover)))
                    })
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_partition(p_disk_kname.clone(), p_kname.clone(), cx);
                    }))
                    .child(
                        div()
                            .w(px(6.5))
                            .h(px(6.5))
                            .rounded_full()
                            .bg(rgba(jewel)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_size(px(11.5))
                            .font_weight(if is_part_selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(rgba(row_fg))
                            .child(vol_name),
                    )
                    .into_any_element()
            })
            .collect();

        div()
            .flex()
            .flex_col()
            .gap(px(1.5))
            .child(
                div()
                    .id((drive_id_prefix, drive_idx))
                    .px(px(8.0))
                    .py(px(5.5))
                    .rounded(px(7.0))
                    .bg(rgba(drive_bg))
                    .when(!is_drive_row_selected, |el| {
                        el.hover(move |s| s.bg(rgba(hover)))
                    })
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_disk(disk_kname_for_drive.clone(), cx);
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_size(px(12.0))
                            .font_weight(if is_drive_active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(rgba(drive_fg))
                            .child(truncate_chars(&disk.model, 14)),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(rgba(size_fg))
                            .child(format_bytes(disk.size_bytes)),
                    ),
            )
            .children((!child_rows.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .children(child_rows)
            }))
            .into_any_element()
    }

    fn render_main(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        match self.mode {
            InspectorMode::Drive => self.render_drive_inspector_workspace(tokens, cx),
            InspectorMode::SpaceAnalysis => self.render_space_analysis_workspace(tokens, cx),
        }
    }

    fn render_drive_inspector_workspace(
        &self,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(disk) = self.active_disk() else {
            return self.render_empty_hardware_workspace(tokens, cx);
        };

        let volumes = disk.effective_volumes();
        let selected_part: Option<PartitionInfo> = match &self.selected_segment {
            Some(SelectedSegment::Partition(pk)) => {
                volumes.iter().find(|v| &v.kname == pk).cloned()
            }
            _ => None,
        };

        let header_title = if self.focus_volume_header {
            match &selected_part {
                Some(part) => truncate_chars(&sidebar_volume_name(part), 32),
                None => "未分配空间".to_string(),
            }
        } else {
            truncate_chars(&disk.model, 32)
        };

        let drive_desc = format!(
            "{} · {}",
            drive_kind_subtitle(&disk),
            format_bytes(disk.size_bytes)
        );
        let header_subtitle = if let Some(busy_msg) = &self.busy_action {
            busy_msg.clone()
        } else if self.focus_volume_header && header_title != disk.model {
            format!("{} · {}", truncate_chars(&disk.model, 24), drive_desc)
        } else {
            drive_desc
        };

        let busy = self.busy_action.is_some();
        let is_mounted = selected_part.as_ref().is_some_and(PartitionInfo::is_mounted);
        let can_mount = selected_part.as_ref().is_some_and(PartitionInfo::can_mount);
        let can_unmount = selected_part
            .as_ref()
            .is_some_and(PartitionInfo::can_unmount);
        let mount_kname = selected_part.as_ref().map(|p| p.kname.clone());
        let unmount_kname = selected_part.as_ref().map(|p| p.kname.clone());
        let eject_disk = disk.clone();

        let open_dir = selected_part
            .as_ref()
            .filter(|p| p.is_mounted())
            .and_then(|p| p.mountpoint.as_ref().map(PathBuf::from));
        let has_open_dir = open_dir.is_some();
        let store_open = self.store.clone();

        let segments = build_partition_segments(&disk);
        let free_bytes = disk_unallocated_bytes(&disk, &volumes);

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(22.0))
                    .py(px(14.0))
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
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
                            .gap(px(2.5))
                            .child(
                                div()
                                    .overflow_hidden()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(tokens.text_primary))
                                    .child(header_title),
                            )
                            .child(
                                div()
                                    .overflow_hidden()
                                    .text_size(px(11.5))
                                    .text_color(rgba(tokens.text_muted))
                                    .child(header_subtitle),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(if is_mounted {
                                toolbar_button(
                                    "disks-btn-unmount",
                                    "卸载",
                                    can_unmount && !busy,
                                    tokens,
                                    cx.listener(move |this, _, _, cx| {
                                        if let Some(k) = unmount_kname.clone() {
                                            this.run_mount_action(k, false, cx);
                                        }
                                    }),
                                )
                            } else {
                                toolbar_button(
                                    "disks-btn-mount",
                                    "装载",
                                    can_mount && !busy,
                                    tokens,
                                    cx.listener(move |this, _, _, cx| {
                                        if let Some(k) = mount_kname.clone() {
                                            this.run_mount_action(k, true, cx);
                                        }
                                    }),
                                )
                            })
                            .children(disk.removable.then(|| {
                                toolbar_button(
                                    "disks-btn-eject",
                                    "推出",
                                    !busy,
                                    tokens,
                                    cx.listener(move |this, _, _, cx| {
                                        this.run_eject_disk(eject_disk.clone(), cx);
                                    }),
                                )
                            }))
                            .child(toolbar_button(
                                "disks-btn-reveal",
                                "在访达中显示",
                                has_open_dir,
                                tokens,
                                move |_, _, cx| {
                                    if let Some(dir) = open_dir.clone() {
                                        open_in_files(&store_open, dir, cx);
                                    }
                                },
                            )),
                    ),
            )
            .children(self.render_notice_banner(tokens, cx))
            .child(
                div()
                    .id("disks-main-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(22.0))
                    .py(px(18.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(self.render_partition_map_bar(&segments, tokens, cx))
                    .child(Self::render_volume_info_card(
                        &disk,
                        selected_part.as_ref(),
                        &volumes,
                        free_bytes,
                        tokens,
                    )),
            )
            .into_any_element()
    }

    fn render_partition_map_bar(
        &self,
        segments: &[MapSegment],
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let track_bg = if tokens.dark {
            0x0B101DFF
        } else {
            0xE2E8F0AA
        };

        let bar_blocks: Vec<AnyElement> = segments
            .iter()
            .enumerate()
            .map(|(idx, seg)| {
                let is_selected = self.selected_segment.as_ref() == Some(&seg.target);
                let target_for_click = seg.target.clone();

                let fill_rgba = if seg.is_unallocated {
                    0x94A3B844
                } else if is_selected {
                    seg.color
                } else {
                    (seg.color & 0xFFFFFF00) | 0xCC
                };
                let hover_rgba = if seg.is_unallocated {
                    0x94A3B866
                } else {
                    seg.color
                };
                let fg_color = rgba(if seg.is_unallocated {
                    tokens.text_secondary
                } else {
                    0xFFFFFFFF
                });
                let sub_fg_color = if seg.is_unallocated {
                    rgba(tokens.text_muted)
                } else {
                    rgba(0xFFFFFFCC)
                };

                let show_sub_text = seg.weight >= 0.14;

                div()
                    .id(("disks-map-block", idx))
                    .w(gpui::relative(seg.weight))
                    .h_full()
                    .relative()
                    .bg(rgba(fill_rgba))
                    .hover(move |s| s.bg(rgba(hover_rgba)))
                    .cursor_pointer()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .px(px(9.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_segment = Some(target_for_click.clone());
                        this.focus_volume_header = true;
                        cx.notify();
                    }))
                    .when(is_selected, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .right_0()
                                .h(px(2.5))
                                .bg(rgba(if seg.is_unallocated {
                                    tokens.accent_text
                                } else {
                                    0xFFFFFFFF
                                })),
                        )
                    })
                    .child(
                        div()
                            .overflow_hidden()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg_color)
                            .child(seg.block_title.clone()),
                    )
                    .children(show_sub_text.then(|| {
                        div()
                            .overflow_hidden()
                            .text_size(px(9.5))
                            .text_color(sub_fg_color)
                            .child(seg.block_sub.clone())
                    }))
                    .children(seg.used_fraction.map(|used_frac| {
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .h(px(3.0))
                            .bg(rgba(0x00000028))
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(used_frac.clamp(0.0, 1.0)))
                                    .bg(rgba(0xFFFFFF80)),
                            )
                    }))
                    .into_any_element()
            })
            .collect();

        let legend_items: Vec<AnyElement> = segments
            .iter()
            .enumerate()
            .map(|(idx, seg)| {
                let is_selected = self.selected_segment.as_ref() == Some(&seg.target);
                let target_for_click = seg.target.clone();
                let dot_color = if seg.is_unallocated {
                    0x94A3B8AA
                } else {
                    seg.color
                };
                let label_fg = if is_selected {
                    tokens.text_primary
                } else {
                    tokens.text_muted
                };

                div()
                    .id(("disks-map-legend", idx))
                    .py(px(2.0))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_segment = Some(target_for_click.clone());
                        this.focus_volume_header = true;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(7.5))
                            .h(px(7.5))
                            .rounded_full()
                            .bg(rgba(dot_color)),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(if is_selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(rgba(label_fg))
                            .child(seg.legend_label.clone()),
                    )
                    .into_any_element()
            })
            .collect();

        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .w_full()
                    .h(px(PARTITION_BAR_HEIGHT))
                    .rounded(px(10.0))
                    .bg(rgba(track_bg))
                    .border_1()
                    .border_color(rgba(tokens.hairline))
                    .overflow_hidden()
                    .flex()
                    .gap(px(2.0))
                    .children(bar_blocks),
            )
            .child(
                div()
                    .px(px(2.0))
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(16.0))
                    .children(legend_items),
            )
            .into_any_element()
    }

    fn render_volume_info_card(
        disk: &DiskInfo,
        selected_part: Option<&PartitionInfo>,
        all_volumes: &[PartitionInfo],
        free_bytes: u64,
        tokens: &ThemeTokens,
    ) -> AnyElement {
        struct VolumeCardData {
            left_usage: String,
            right_usage: String,
            gauge_frac: f32,
            gauge_color: u32,
            fstype: String,
            mountpoint: String,
            dev_node: String,
            capacity: String,
            bus: String,
            uuid: String,
        }

        let gauge_track = if tokens.dark {
            0xFFFFFF1C
        } else {
            0x0F172A14
        };

        let data = if let Some(part) = selected_part {
            let part_idx = all_volumes
                .iter()
                .position(|v| v.kname == part.kname)
                .unwrap_or(0);
            let jewel = partition_jewel_color(part, part_idx);

            let (left_usage, right_usage, gauge_frac, gauge_color) =
                if let Some(usage) = &part.usage {
                    let f = usage.usage_fraction();
                    (
                        format!("已用 {}", format_bytes(usage.used_bytes)),
                        format!("可用 {}", format_bytes(usage.avail_bytes)),
                        f,
                        usage_gauge_color(f, jewel, tokens),
                    )
                } else if part.is_swap() {
                    (
                        format!("交换空间 {}", format_bytes(part.size_bytes)),
                        "系统虚拟内存".to_string(),
                        1.0_f32,
                        (jewel & 0xFFFFFF00) | 0x88,
                    )
                } else {
                    (
                        "未装载".to_string(),
                        format!("容量 {}", format_bytes(part.size_bytes)),
                        0.0_f32,
                        jewel,
                    )
                };

            let fstype = part
                .fstype
                .clone()
                .unwrap_or_else(|| "未格式化".to_string());
            let mountpoint = if part.is_swap() {
                "交换空间".to_string()
            } else {
                part.mountpoint
                    .clone()
                    .unwrap_or_else(|| "未装载".to_string())
            };
            let uuid = part.uuid.clone().unwrap_or_else(|| "—".to_string());

            VolumeCardData {
                left_usage,
                right_usage,
                gauge_frac,
                gauge_color,
                fstype,
                mountpoint,
                dev_node: part.dev_path.clone(),
                capacity: format_bytes(part.size_bytes),
                bus: disk.transport_badge.clone(),
                uuid,
            }
        } else {
            let display_free = if all_volumes.is_empty() {
                disk.size_bytes
            } else {
                free_bytes
            };
            VolumeCardData {
                left_usage: "未分配空间".to_string(),
                right_usage: format!("可用 {}", format_bytes(display_free)),
                gauge_frac: 0.0_f32,
                gauge_color: 0x94A3B888,
                fstype: "未格式化".to_string(),
                mountpoint: "—".to_string(),
                dev_node: disk.dev_path.clone(),
                capacity: format_bytes(display_free),
                bus: disk.transport_badge.clone(),
                uuid: "—".to_string(),
            }
        };

        surface_card(tokens)
            .p(px(18.0))
            .flex()
            .flex_col()
            .child(
                div()
                    .pb(px(16.0))
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .text_size(px(12.0))
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgba(tokens.text_primary))
                                    .child(data.left_usage),
                            )
                            .child(
                                div()
                                    .text_color(rgba(tokens.text_muted))
                                    .child(data.right_usage),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(8.0))
                            .rounded_full()
                            .bg(rgba(gauge_track))
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(data.gauge_frac.clamp(0.0, 1.0)))
                                    .rounded_full()
                                    .bg(rgba(data.gauge_color)),
                            ),
                    ),
            )
            .child(
                div()
                    .pt(px(10.0))
                    .flex()
                    .gap(px(24.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(spec_kv_row("文件系统", data.fstype, false, tokens))
                            .child(spec_kv_row("挂载点", data.mountpoint, true, tokens))
                            .child(spec_kv_row("设备节点", data.dev_node, true, tokens)),
                    )
                    .child(div().w(px(1.0)).bg(rgba(tokens.hairline)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(spec_kv_row("容量", data.capacity, false, tokens))
                            .child(spec_kv_row("连接总线", data.bus, true, tokens))
                            .child(spec_kv_row("UUID", data.uuid, true, tokens)),
                    ),
            )
            .into_any_element()
    }

    fn render_empty_hardware_workspace(
        &self,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .children(self.render_notice_banner(tokens, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p(px(24.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(tokens.text_secondary))
                            .child(if self.loading_inventory {
                                "正在加载磁盘…"
                            } else {
                                "未检测到磁盘"
                            }),
                    )
                    .children((!self.loading_inventory).then(|| {
                        toolbar_button(
                            "disks-empty-refresh",
                            "刷新",
                            true,
                            tokens,
                            cx.listener(|this, _, _, cx| {
                                this.refresh_inventory(cx);
                            }),
                        )
                    })),
            )
            .into_any_element()
    }

    fn render_space_analysis_workspace(
        &self,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let total_bytes: u64 = self
            .space_entries
            .iter()
            .fold(0_u64, |acc, e| acc.saturating_add(e.size_bytes));
        let store_home = self.store.clone();
        let home_dir = self.home_root.clone();

        let subtitle = if self.space_scanning && self.space_entries.is_empty() {
            format!("{} · 正在计算…", self.home_root.display())
        } else {
            format!(
                "{} · 已用 {}",
                self.home_root.display(),
                format_bytes(total_bytes)
            )
        };

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(22.0))
                    .py(px(14.0))
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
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
                            .gap(px(2.5))
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(tokens.text_primary))
                                    .child("存储空间分析"),
                            )
                            .child(
                                div()
                                    .overflow_hidden()
                                    .text_size(px(11.5))
                                    .text_color(rgba(tokens.text_muted))
                                    .child(subtitle),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(toolbar_button(
                                "disks-radar-reveal",
                                "在访达中显示",
                                true,
                                tokens,
                                move |_, _, cx| open_in_files(&store_home, home_dir.clone(), cx),
                            ))
                            .child(toolbar_button(
                                "disks-radar-rescan",
                                if self.space_scanning {
                                    "扫描中…"
                                } else {
                                    "刷新"
                                },
                                !self.space_scanning,
                                tokens,
                                cx.listener(|this, _, _, cx| {
                                    this.trigger_space_scan(cx);
                                }),
                            )),
                    ),
            )
            .children(self.render_notice_banner(tokens, cx))
            .child(
                div()
                    .id("disks-radar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(22.0))
                    .py(px(18.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(self.render_space_analysis_body(total_bytes, tokens)),
            )
            .into_any_element()
    }

    fn render_space_analysis_body(&self, total_bytes: u64, tokens: &ThemeTokens) -> AnyElement {
        if self.space_scanning && self.space_entries.is_empty() {
            return div()
                .py(px(40.0))
                .flex()
                .justify_center()
                .text_size(px(13.0))
                .text_color(rgba(tokens.text_muted))
                .child("正在计算存储空间…")
                .into_any_element();
        }

        let top_entries: Vec<DirUsageEntry> = self
            .space_entries
            .iter()
            .take(SPACE_RADAR_TOP_LIMIT)
            .cloned()
            .collect();

        if top_entries.is_empty() {
            return div()
                .py(px(40.0))
                .flex()
                .justify_center()
                .text_size(px(13.0))
                .text_color(rgba(tokens.text_muted))
                .child("无可显示的项目")
                .into_any_element();
        }

        let max_entry_bytes = top_entries.first().map_or(1, |e| e.size_bytes.max(1));

        let spectrum_head: Vec<&DirUsageEntry> = top_entries.iter().take(6).collect();
        let head_sum: u64 = spectrum_head.iter().map(|e| e.size_bytes).sum();
        let other_bytes = total_bytes.saturating_sub(head_sum);

        let mut spectrum_items: Vec<(String, u64, u32)> = spectrum_head
            .iter()
            .enumerate()
            .filter(|(_, e)| e.size_bytes > 0)
            .map(|(i, e)| (e.name.clone(), e.size_bytes, radar_waterfall_color(i)))
            .collect();
        if other_bytes > 0 {
            spectrum_items.push(("其他".to_string(), other_bytes, 0x64748BCC));
        }
        let spec_count = spectrum_items.len().max(1);
        let spec_floor = (0.05_f32).min(0.42 / (spec_count as f32));
        let spec_rem = (1.0 - spec_floor * (spec_count as f32)).max(0.1);
        let raw_weights: Vec<f32> = spectrum_items
            .iter()
            .map(|(_, b, _)| {
                let share = if total_bytes > 0 {
                    (*b as f64 / total_bytes as f64) as f32
                } else {
                    1.0 / (spec_count as f32)
                };
                spec_floor + share * spec_rem
            })
            .collect();
        let weight_sum: f32 = raw_weights.iter().sum::<f32>().max(0.001);

        let track_bg = if tokens.dark {
            0x0B101DFF
        } else {
            0xE2E8F0AA
        };
        let home_root = self.home_root.clone();

        div()
            .flex()
            .flex_col()
            .gap(px(18.0))
            .children((!spectrum_items.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .w_full()
                            .h(px(28.0))
                            .rounded(px(8.5))
                            .bg(rgba(track_bg))
                            .border_1()
                            .border_color(rgba(tokens.hairline))
                            .overflow_hidden()
                            .flex()
                            .gap(px(2.0))
                            .children(spectrum_items.iter().enumerate().map(
                                |(i, (name, _, color))| {
                                    let w = raw_weights[i] / weight_sum;
                                    div()
                                        .w(gpui::relative(w))
                                        .h_full()
                                        .bg(rgba(*color))
                                        .px(px(7.0))
                                        .overflow_hidden()
                                        .flex()
                                        .items_center()
                                        .children((w >= 0.12).then(|| {
                                            div()
                                                .overflow_hidden()
                                                .text_size(px(10.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgba(0xFFFFFFFF))
                                                .child(truncate_chars(name, 12))
                                        }))
                                },
                            )),
                    )
                    .child(
                        div()
                            .px(px(2.0))
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(16.0))
                            .children(spectrum_items.iter().map(|(name, bytes, color)| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .w(px(7.5))
                                            .h(px(7.5))
                                            .rounded_full()
                                            .bg(rgba(*color)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(rgba(tokens.text_muted))
                                            .child(format!(
                                                "{} {}",
                                                truncate_chars(name, 14),
                                                format_bytes(*bytes)
                                            )),
                                    )
                            })),
                    )
            }))
            .child(
                surface_card(tokens)
                    .p(px(0.0))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .children(top_entries.into_iter().enumerate().map(|(idx, entry)| {
                        let waterfall_ratio = if entry.size_bytes > 0 {
                            ((entry.size_bytes as f64 / max_entry_bytes as f64) as f32)
                                .clamp(0.02, 1.0)
                        } else {
                            0.0
                        };
                        let bar_color = radar_waterfall_color(idx);
                        let wf_track = if tokens.dark {
                            0xFFFFFF14
                        } else {
                            0x0F172A10
                        };
                        let target_dir = if entry.is_dir {
                            entry.path.clone()
                        } else {
                            home_root.clone()
                        };
                        let store_open = self.store.clone();
                        let count_text = if entry.is_dir {
                            format!(" · {} 项", entry.file_count)
                        } else {
                            String::new()
                        };

                        div()
                            .px(px(18.0))
                            .py(px(10.0))
                            .when(idx > 0, |el| {
                                el.border_t_1().border_color(rgba(tokens.hairline))
                            })
                            .flex()
                            .items_center()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .w(px(210.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .w(px(7.5))
                                            .h(px(7.5))
                                            .rounded_full()
                                            .bg(rgba(bar_color)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .flex()
                                            .items_baseline()
                                            .child(
                                                div()
                                                    .overflow_hidden()
                                                    .text_size(px(12.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(rgba(tokens.text_primary))
                                                    .child(truncate_chars(&entry.name, 18)),
                                            )
                                            .children((!count_text.is_empty()).then(|| {
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(rgba(tokens.text_muted))
                                                    .child(count_text)
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(6.5))
                                    .rounded_full()
                                    .bg(rgba(wf_track))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(gpui::relative(waterfall_ratio))
                                            .rounded_full()
                                            .bg(rgba(bar_color)),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(84.0))
                                    .flex()
                                    .justify_end()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgba(tokens.text_primary))
                                    .child(format_bytes(entry.size_bytes)),
                            )
                            .child(toolbar_button(
                                ("disks-radar-open", idx),
                                "打开",
                                true,
                                tokens,
                                move |_, _, cx| {
                                    open_in_files(&store_open, target_dir.clone(), cx);
                                },
                            ))
                    })),
            )
            .into_any_element()
    }

    fn render_notice_banner(
        &self,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let banner = self.notice.as_ref()?;
        let (bg, border, fg) = if banner.is_error {
            if tokens.dark {
                (0xEF44442C, 0xEF444466, 0xFCA5A5FF)
            } else {
                (0xEF444418, 0xDC262644, 0xB91C1CFF)
            }
        } else if tokens.dark {
            (0x10B9812A, 0x10B98166, 0x6EE7B7FF)
        } else {
            (0x10B98118, 0x05966944, 0x047857FF)
        };

        let hover = tokens.pill_hover_bg;

        Some(
            div()
                .mx(px(22.0))
                .mt(px(12.0))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(9.0))
                .bg(rgba(bg))
                .border_1()
                .border_color(rgba(border))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.0))
                        .text_color(rgba(fg))
                        .child(banner.text.clone()),
                )
                .child(
                    div()
                        .id("disks-banner-dismiss")
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(rgba(hover)))
                        .text_size(px(12.5))
                        .text_color(rgba(fg))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.notice = None;
                            cx.notify();
                        }))
                        .child("×"),
                )
                .into_any_element(),
        )
    }
}

impl Focusable for DisksApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_disks_app(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<DisksApp>>> {
    open_standard_window(
        "磁盘工具",
        "tandem-disks",
        WINDOW_WIDTH,
        WINDOW_HEIGHT,
        move |window, cx| DisksApp::new(store, window, cx),
        cx,
    )
}

impl Render for DisksApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx);
        let tokens = state.tokens();
        let controls = state.window_controls_style();
        let store_close = self.store.clone();

        let sidebar = self.render_sidebar(&tokens, cx);
        let main = self.render_main(&tokens, cx);

        app_shell_layout(
            window,
            "disks",
            "磁盘工具",
            "",
            SIDEBAR_WIDTH,
            controls,
            &tokens,
            sidebar,
            main,
            move |_, window, cx| close_builtin_window(&store_close, catalog::DISKS_ID, window, cx),
        )
        .track_focus(&self.focus_handle)
        .on_key_down(cx.listener(Self::on_key_down))
    }
}

fn open_in_files(store: &Entity<ShellStore>, dir: PathBuf, cx: &mut App) {
    store.update(cx, |s, cx| {
        s.files_initial_dir = Some(dir);
        cx.notify();
    });
    open_files_window(store, cx);
}

fn default_segment_for_disk(volumes: &[PartitionInfo]) -> SelectedSegment {
    if let Some(root) = volumes
        .iter()
        .find(|v| v.mountpoint.as_deref() == Some("/"))
    {
        return SelectedSegment::Partition(root.kname.clone());
    }
    if let Some(mounted) = volumes.iter().find(|v| v.is_mounted()) {
        return SelectedSegment::Partition(mounted.kname.clone());
    }
    if let Some(first) = volumes.first() {
        return SelectedSegment::Partition(first.kname.clone());
    }
    SelectedSegment::Unallocated
}

fn disk_unallocated_bytes(disk: &DiskInfo, volumes: &[PartitionInfo]) -> u64 {
    let has_phys_parts = volumes.iter().any(|v| v.dev_type == "part");
    let allocated: u64 = volumes
        .iter()
        .filter(|v| !has_phys_parts || v.dev_type == "part")
        .fold(0_u64, |acc, v| acc.saturating_add(v.size_bytes));
    disk.size_bytes.saturating_sub(allocated)
}

fn build_partition_segments(disk: &DiskInfo) -> Vec<MapSegment> {
    let volumes = disk.effective_volumes();
    if volumes.is_empty() {
        let size_label = format_bytes(disk.size_bytes);
        return vec![MapSegment {
            target: SelectedSegment::Unallocated,
            block_title: "未分配".to_string(),
            block_sub: size_label.clone(),
            legend_label: format!("未分配 {size_label}"),
            size_bytes: disk.size_bytes.max(1),
            weight: 1.0,
            color: 0x94A3B844,
            used_fraction: None,
            is_unallocated: true,
        }];
    }

    let mut segments = Vec::with_capacity(volumes.len() + 1);
    for (idx, part) in volumes.iter().enumerate() {
        let color = partition_jewel_color(part, idx);
        let role = partition_map_role(part);
        let size_str = format_bytes(part.size_bytes);
        let used_fraction = part.usage.as_ref().map(|u| u.usage_fraction());

        let legend_label = if matches!(role.as_str(), "EFI" | "SWAP") {
            format!("{role} {size_str}")
        } else if let Some(fs) = part.fstype.as_deref().filter(|s| !s.is_empty()) {
            format!("{role} ({fs}) {size_str}")
        } else {
            format!("{role} {size_str}")
        };

        segments.push(MapSegment {
            target: SelectedSegment::Partition(part.kname.clone()),
            block_title: role,
            block_sub: size_str,
            legend_label,
            size_bytes: part.size_bytes,
            weight: 0.0,
            color,
            used_fraction,
            is_unallocated: false,
        });
    }

    let free_bytes = disk_unallocated_bytes(disk, &volumes);
    if free_bytes >= MIN_UNALLOCATED_BYTES {
        let free_str = format_bytes(free_bytes);
        segments.push(MapSegment {
            target: SelectedSegment::Unallocated,
            block_title: "未分配".to_string(),
            block_sub: free_str.clone(),
            legend_label: format!("未分配 {free_str}"),
            size_bytes: free_bytes,
            weight: 0.0,
            color: 0x94A3B844,
            used_fraction: None,
            is_unallocated: true,
        });
    }

    let count = segments.len().max(1);
    let total_bytes: f64 = segments.iter().map(|s| s.size_bytes as f64).sum();
    let floor = (0.085_f32).min(0.60 / (count as f32));
    let rem_budget = (1.0 - floor * (count as f32)).max(0.1);

    let mut weight_sum = 0.0_f32;
    for seg in &mut segments {
        let raw_share = if total_bytes > 0.0 {
            (seg.size_bytes as f64 / total_bytes) as f32
        } else {
            1.0 / (count as f32)
        };
        seg.weight = floor + raw_share * rem_budget;
        weight_sum += seg.weight;
    }

    if weight_sum > 0.0 {
        for seg in &mut segments {
            seg.weight /= weight_sum;
        }
    }

    segments
}

fn drive_kind_subtitle(disk: &DiskInfo) -> String {
    let tran = disk.transport.to_ascii_lowercase();
    let bus = if tran == "nvme" || disk.kname.starts_with("nvme") {
        Some("NVMe")
    } else if tran == "usb" {
        Some("USB")
    } else if tran == "sata" {
        Some("SATA")
    } else if tran == "virtio" {
        Some("VirtIO")
    } else if tran == "mmc" {
        Some("MMC")
    } else if tran == "scsi" || tran == "sas" {
        Some("SCSI")
    } else {
        None
    };

    if disk.kind == DriveKind::Virtual || disk.dev_type == "loop" {
        "虚拟磁盘".to_string()
    } else if disk.removable {
        match bus {
            Some(b) => format!("{b} 外接磁盘"),
            None => "外接磁盘".to_string(),
        }
    } else {
        match bus {
            Some(b) => format!("{b} 物理磁盘"),
            None => "物理磁盘".to_string(),
        }
    }
}

fn sidebar_volume_name(part: &PartitionInfo) -> String {
    let mp = part.mountpoint.as_deref().unwrap_or("");
    if mp == "/boot/efi" || mp == "/efi" {
        return "EFI".to_string();
    }
    if part.is_swap() {
        return "SWAP".to_string();
    }
    if let Some(lbl) = part.label.as_deref().filter(|s| !s.is_empty()) {
        return lbl.to_string();
    }
    if !mp.is_empty() {
        if matches!(mp, "/" | "/home" | "/boot" | "/var" | "/usr") {
            return mp.to_string();
        }
        if let Some(leaf) = std::path::Path::new(mp)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
        {
            return leaf;
        }
        return mp.to_string();
    }
    if part
        .fstype
        .as_deref()
        .is_some_and(|fs| fs.eq_ignore_ascii_case("vfat"))
        && part.size_bytes <= 2 * 1024 * 1024 * 1024
    {
        return "EFI".to_string();
    }
    part.name.clone()
}

fn partition_map_role(part: &PartitionInfo) -> String {
    let mp = part.mountpoint.as_deref().unwrap_or("");
    if mp == "/boot/efi" || mp == "/efi" {
        return "EFI".to_string();
    }
    if part.is_swap() {
        return "SWAP".to_string();
    }
    if !mp.is_empty() {
        if matches!(mp, "/" | "/home" | "/boot" | "/var" | "/usr") {
            return mp.to_string();
        }
        if let Some(leaf) = std::path::Path::new(mp)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
        {
            return truncate_chars(&leaf, 12);
        }
        return truncate_chars(mp, 12);
    }
    if let Some(lbl) = part.label.as_deref().filter(|s| !s.is_empty()) {
        return truncate_chars(lbl, 12);
    }
    if part
        .fstype
        .as_deref()
        .is_some_and(|fs| fs.eq_ignore_ascii_case("vfat"))
        && part.size_bytes <= 2 * 1024 * 1024 * 1024
    {
        return "EFI".to_string();
    }
    truncate_chars(&part.name, 12)
}

fn partition_jewel_color(part: &PartitionInfo, idx: usize) -> u32 {
    let fs = part.fstype.as_deref().unwrap_or("").to_ascii_lowercase();
    let mp = part.mountpoint.as_deref().unwrap_or("");

    if mp == "/boot/efi"
        || mp == "/efi"
        || matches!(fs.as_str(), "vfat" | "fat32" | "fat16" | "msdos")
    {
        0x10B981FF
    } else if part.is_swap()
        || part.dev_type == "crypt"
        || fs.contains("luks")
        || fs == "lvm2_member"
    {
        0x8B5CF6FF
    } else if mp == "/" {
        0x3B82F6FF
    } else if mp == "/home" {
        0x0EA5E9FF
    } else if mp == "/boot" {
        0x14B8A6FF
    } else if part.removable || matches!(fs.as_str(), "exfat" | "ntfs" | "ntfs3") {
        0xF59E0BFF
    } else if matches!(fs.as_str(), "btrfs" | "xfs" | "zfs") {
        0x06B6D4FF
    } else {
        const PALETTE: [u32; 5] = [
            0x3B82F6FF, 0x14B8A6FF, 0x6366F1FF, 0xEC4899FF, 0xF97316FF,
        ];
        PALETTE[idx % PALETTE.len()]
    }
}

fn usage_gauge_color(fraction: f32, normal_color: u32, tokens: &ThemeTokens) -> u32 {
    if fraction >= 0.90 {
        if tokens.dark { 0xF87171FF } else { 0xEF4444FF }
    } else if fraction >= 0.75 {
        if tokens.dark { 0xFBBF24FF } else { 0xF59E0BFF }
    } else {
        normal_color
    }
}

fn radar_waterfall_color(rank: usize) -> u32 {
    const COLORS: [u32; 7] = [
        0x3B82F6FF,
        0x8B5CF6FF,
        0x10B981FF,
        0x0EA5E9FF,
        0xF59E0BFF,
        0x14B8A6FF,
        0x6366F1FF,
    ];
    COLORS[rank % COLORS.len()]
}

fn toolbar_button<F>(
    id: impl Into<ElementId>,
    label: &'static str,
    enabled: bool,
    tokens: &ThemeTokens,
    on_click: F,
) -> Stateful<gpui::Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let (bg, fg, hover) = if enabled {
        (
            tokens.pill_inactive_bg,
            tokens.text_primary,
            tokens.pill_hover_bg,
        )
    } else {
        let dim_bg = if tokens.dark {
            0xFFFFFF08
        } else {
            0x0F172A05
        };
        let dim_fg = if tokens.dark {
            0x8C98B255
        } else {
            0x64748B66
        };
        (dim_bg, dim_fg, dim_bg)
    };

    div()
        .id(id)
        .px(px(10.0))
        .py(px(4.5))
        .rounded(px(7.0))
        .bg(rgba(bg))
        .border_1()
        .border_color(rgba(tokens.hairline))
        .when(enabled, |el| {
            el.cursor_pointer().hover(move |s| s.bg(rgba(hover)))
        })
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgba(fg))
        .on_click(move |ev, window, cx| {
            if enabled {
                on_click(ev, window, cx);
            }
        })
        .child(label)
}

fn sidebar_section_header(title: &'static str, tokens: &ThemeTokens) -> gpui::Div {
    div()
        .px(px(8.0))
        .py(px(2.0))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgba(tokens.text_muted))
        .child(title)
}

fn sidebar_empty_hint(text: &'static str, tokens: &ThemeTokens) -> gpui::Div {
    div()
        .px(px(8.0))
        .py(px(4.0))
        .text_size(px(11.5))
        .text_color(rgba(tokens.text_muted))
        .child(text)
}

fn spec_kv_row(
    key: &'static str,
    value: String,
    top_border: bool,
    tokens: &ThemeTokens,
) -> gpui::Div {
    div()
        .py(px(9.0))
        .when(top_border, |el| {
            el.border_t_1().border_color(rgba(tokens.hairline))
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(rgba(tokens.text_muted))
                .child(key),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .justify_end()
                .overflow_hidden()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(tokens.text_primary))
                .child(truncate_chars(&value, 38)),
        )
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    let mut chars = input.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}
