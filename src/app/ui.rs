use super::icons;
use super::{DragPayload, SidebarControls, UpdateBanner, ViewerApp};
use crate::config::CameraConfig;
use crate::layout::{FitMode, Layout};
use crate::ptz::{
    call_patrol_number, ParkAction, ParkActionStatus, PatrolListStatus, PresetListStatus, PtzVector,
    PTZ_MOVE_SPEED, PTZ_ZOOM_SPEED,
};
use crate::stream::log_stream_debug_rows;
use crate::views::View;
use eframe::egui;
use egui::{Color32, Id, Rect, Sense, Vec2};
use std::time::Instant;
use tracing::{info, warn};

use super::settings::{clamp_sidebar_controls_height, clamp_sidebar_width, PANEL_BG};
use super::theme;

impl ViewerApp {
    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui, view_idx: usize, is_aux: bool) {
        let accent = self.accent;
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let brand = if is_aux {
                format!("{}  ·  2", self.app_name)
            } else if self.aux_open {
                format!("{}  ·  1", self.app_name)
            } else {
                self.app_name.clone()
            };
            let scale = self.ui_scale;
            let row_h = (30.0 * scale).max(26.0);
            let brand_font =
                egui::FontId::new(18.0 * scale, egui::FontFamily::Name("semibold".into()));
            let brand_w = ui
                .painter()
                .layout_no_wrap(brand.clone(), brand_font.clone(), theme::TEXT)
                .size()
                .x;
            ui.allocate_ui_with_layout(
                Vec2::new(brand_w, row_h),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_height(row_h);
                    ui.label(
                        egui::RichText::new(brand)
                            .font(brand_font)
                            .color(theme::TEXT),
                    );
                },
            );
            ui.add_space(6.0);

            let view_names: Vec<String> = self.views.views.iter().map(|v| v.name.clone()).collect();
            let mut active = view_idx;
            egui::ComboBox::from_id_salt(("view_select", is_aux))
                .selected_text(
                    view_names
                        .get(active)
                        .cloned()
                        .unwrap_or_else(|| "View".into()),
                )
                .width(128.0)
                .show_ui(ui, |ui| {
                    for (i, name) in view_names.iter().enumerate() {
                        if ui.selectable_label(i == active, name).clicked() {
                            active = i;
                        }
                    }
                });
            if active != view_idx {
                if is_aux {
                    self.aux_view = active;
                    self.aux_fullscreen_slot = None;
                } else {
                    self.views.active = active;
                    self.exit_fullscreen();
                }
                self.mark_views_dirty();
                self.save_ui_prefs();
            }

            if theme::icon_button(ui, icons::PLUS, false, accent)
                .on_hover_text("New view")
                .clicked()
            {
                let name = format!("View {}", self.views.views.len() + 1);
                let layout = self.views.view(view_idx).layout;
                self.views.views.push(View::new(name, layout));
                let idx = self.views.views.len() - 1;
                if is_aux {
                    self.aux_view = idx;
                    self.aux_fullscreen_slot = None;
                } else {
                    self.views.active = idx;
                    self.exit_fullscreen();
                }
                self.mark_views_dirty();
                self.save_ui_prefs();
            }

            if !is_aux {
                if theme::icon_button(ui, icons::PENCIL_SIMPLE, false, accent)
                    .on_hover_text("Rename view")
                    .clicked()
                {
                    self.rename_buffer = self.views.active_view().name.clone();
                    self.show_rename = true;
                }
            }

            let can_delete = self.views.views.len() > 1;
            if ui
                .add_enabled_ui(can_delete, |ui| {
                    theme::icon_button(ui, icons::TRASH, false, accent)
                })
                .inner
                .on_hover_text("Delete view")
                .clicked()
            {
                let idx = view_idx;
                self.views.views.remove(idx);
                if self.views.active >= self.views.views.len() {
                    self.views.active = self.views.views.len() - 1;
                }
                self.clamp_aux_view();
                self.exit_fullscreen();
                self.aux_fullscreen_slot = None;
                self.mark_views_dirty();
                self.save_ui_prefs();
            }

            {
                let dirty = self.views.is_dirty();
                if ui
                    .add_enabled_ui(dirty, |ui| {
                        theme::icon_button(ui, icons::FLOPPY_DISK, dirty, accent)
                    })
                    .inner
                    .on_hover_text(if dirty {
                        "Save views (unsaved changes)"
                    } else {
                        "Views saved"
                    })
                    .clicked()
                {
                    self.save_views_now();
                }
            }

            ui.add_space(8.0);

            let current_layout = self.views.view(view_idx).layout;
            let no_cam_fs = if is_aux {
                self.aux_fullscreen_slot.is_none()
            } else {
                self.fullscreen_slot.is_none()
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for layout in Layout::all() {
                    if theme::chip(
                        ui,
                        current_layout == *layout && no_cam_fs,
                        layout.label(),
                        accent,
                    )
                    .on_hover_text(match layout {
                        Layout::One => "Single camera",
                        Layout::Two => "Two cameras stacked (vertical split)",
                        Layout::Grid2 => "2×2 grid",
                        Layout::Grid3 => "3×3 grid",
                        Layout::Grid4 => "4×4 grid",
                        Layout::Grid5 => "5×5 grid",
                        Layout::Grid6x5 => "6×5 grid",
                        Layout::Grid6 => "6×6 grid",
                    })
                    .clicked()
                    {
                        self.set_layout_at(view_idx, *layout);
                    }
                }
            });

            ui.add_space(6.0);
            let audio_label = if self.audio_enabled {
                icons::SPEAKER_HIGH
            } else {
                icons::SPEAKER_SLASH
            };
            let audio_tip = if !self.audio_enabled {
                "Audio off — click to hear the selected camera (PCMU/PCMA intercoms)".to_string()
            } else if let Some(id) = self.sidebar_ptz_cam.as_deref() {
                format!("Audio on — listening to {id}. Click to mute.")
            } else {
                "Audio on — select a camera to listen".to_string()
            };
            if theme::icon_button(ui, audio_label, self.audio_enabled, accent)
                .on_hover_text(audio_tip)
                .clicked()
            {
                self.audio_enabled = !self.audio_enabled;
                self.save_ui_prefs();
                self.sync_listen_audio();
                info!(audio = self.audio_enabled, "camera audio toggled");
            }

            if self.gate_draft.is_configured() {
                let gate_busy = self.gate_busy();
                let gate_tip = if let Some(msg) = self.gate_status_text() {
                    format!("{msg} · Share · confirm with Enter or ✕")
                } else {
                    "Open gates (confirms first). DualShock Share, then Enter or ✕.".to_string()
                };
                let gate_enabled = !gate_busy && !self.pending_gate_confirm;
                let gate_label = if gate_busy {
                    "Opening…".to_string()
                } else {
                    icons::labeled(icons::DOOR_OPEN, "Open Gate")
                };
                if theme::text_button(ui, &gate_label, gate_enabled)
                    .on_hover_text(gate_tip)
                    .clicked()
                    && gate_enabled
                {
                    self.prompt_open_gates();
                }
            }
            if !is_aux {
                if theme::icon_button(ui, icons::CORNERS_OUT, self.window_fullscreen, accent)
                    .on_hover_text(
                        "OS / monitor fullscreen (Esc / right-click grid / Triangle to toggle)",
                    )
                    .clicked()
                {
                    let on = !self.window_fullscreen;
                    self.set_window_fullscreen(ui.ctx(), on);
                }
                if theme::icon_button(ui, icons::MONITOR, self.aux_open, accent)
                    .on_hover_text(
                        "Open a second window for another monitor (shared PTZ selection)",
                    )
                    .clicked()
                {
                    self.aux_open = !self.aux_open;
                    if self.aux_open {
                        self.ensure_distinct_aux_view();
                    }
                }
            } else {
                if theme::icon_button(ui, icons::CORNERS_OUT, self.aux_window_fullscreen, accent)
                    .on_hover_text("OS / monitor fullscreen for this window (Esc to toggle)")
                    .clicked()
                {
                    let on = !self.aux_window_fullscreen;
                    self.aux_window_fullscreen = on;
                }
                if theme::icon_button(ui, icons::X, false, accent)
                    .on_hover_text("Close second window")
                    .clicked()
                {
                    self.aux_open = false;
                }
            }

            let fs_slot = if is_aux {
                self.aux_fullscreen_slot
            } else {
                self.fullscreen_slot
            };
            if fs_slot.is_some() {
                if theme::icon_button(ui, icons::ARROW_U_UP_LEFT, false, accent)
                    .on_hover_text("Exit camera fullscreen")
                    .clicked()
                {
                    if is_aux {
                        self.exit_aux_fullscreen();
                    } else {
                        self.exit_fullscreen();
                    }
                }
                if let Some(slot) = fs_slot {
                    let label = self
                        .views
                        .view(view_idx)
                        .slots
                        .get(slot)
                        .and_then(|s| s.as_ref())
                        .and_then(|id| self.camera_by_id(id))
                        .map(|c| {
                            if c.ptz.is_some() {
                                format!("PTZ: {}", c.name)
                            } else {
                                format!("{} (no PTZ)", c.name)
                            }
                        })
                        .unwrap_or_else(|| "PTZ: —".into());
                    ui.colored_label(self.accent, label);
                }
            }

            if !is_aux {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::icon_button(ui, icons::GEAR, self.show_settings, accent)
                        .on_hover_text("Settings — NVR, gates, decode width, log file, accent")
                        .clicked()
                    {
                        self.show_settings = !self.show_settings;
                        if self.show_settings {
                            self.sync_decode_width_drafts();
                        }
                    }
                    if self.paused {
                        ui.colored_label(
                            Color32::from_rgb(255, 180, 80),
                            icons::labeled(icons::PAUSE, "Paused (background)"),
                        );
                    }
                });
            }
        });
        theme::paint_bottom_hairline(ui);

        if self.show_rename {
            egui::Window::new("Rename view")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ui.ctx(), |ui| {
                    ui.text_edit_singleline(&mut self.rename_buffer);
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            let name = self.rename_buffer.trim().to_string();
                            if !name.is_empty() {
                                self.views.active_view_mut().name = name;
                                self.mark_views_dirty();
                                self.save_ui_prefs();
                            }
                            self.show_rename = false;
                        }
                        if ui.button("Cancel").clicked() {
                            self.show_rename = false;
                        }
                    });
                });
        }
    }

    /// Side panel with an explicit width we own. Built-in egui resize fights widgets
    /// that allocate infinite width in horizontal layouts, so we use `exact_width`
    /// plus a custom drag handle on the right edge.
    pub(super) fn show_resizable_camera_sidebar(
        &mut self,
        ctx: &egui::Context,
        view_idx: usize,
        is_aux: bool,
        id: &'static str,
    ) {
        let width = clamp_sidebar_width(self.sidebar_width);
        let panel = egui::SidePanel::left(id)
            .exact_width(width)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(PANEL_BG)
                    .inner_margin(egui::Margin::symmetric(8, 8)),
            )
            .show(ctx, |ui| {
                ui.set_max_width(ui.max_rect().width());
                self.camera_sidebar(ui, view_idx, is_aux);
            });

        let rect = panel.response.rect;
        let resize_id = Id::new((id, "resize_handle"));
        egui::Area::new(resize_id)
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(rect.right() - 4.0, rect.top()))
            .interactable(true)
            .show(ctx, |ui| {
                let size = Vec2::new(8.0, rect.height());
                let (_r, response) = ui.allocate_exact_size(size, Sense::drag());
                if response.hovered() || response.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    ui.painter().rect_filled(
                        response.rect,
                        0.0,
                        if response.dragged() {
                            self.accent.linear_multiply(0.55)
                        } else {
                            Color32::from_rgba_unmultiplied(
                                self.accent.r(),
                                self.accent.g(),
                                self.accent.b(),
                                40,
                            )
                        },
                    );
                }
                if response.dragged() {
                    let next = clamp_sidebar_width(self.sidebar_width + response.drag_delta().x);
                    if (next - self.sidebar_width).abs() > 0.1 {
                        self.sidebar_width = next;
                    }
                }
                if response.drag_stopped() {
                    self.sidebar_width = clamp_sidebar_width(self.sidebar_width);
                    self.save_ui_prefs();
                }
            });
    }

    pub(super) fn camera_sidebar(&mut self, ui: &mut egui::Ui, view_idx: usize, is_aux: bool) {
        let mut lib_drop: Option<(String, usize, usize)> = None;
        let mut select_cam: Option<String> = None;
        let mut assign_cam: Option<String> = None;

        ui.set_max_width(ui.max_rect().width());
        let filter = self.sidebar_filter.to_ascii_lowercase();
        let active_ids = self.view_camera_ids_at(view_idx);
        let selected_ptz = self.sidebar_ptz_cam.clone();
        let dragging_library = matches!(&self.cross_drag, Some(DragPayload::FromLibrary(_)))
            || ui.ctx().dragged_id().is_some();

        let available = ui.available_height();
        let handle_h = 8.0;
        let max_controls = (available - 80.0 - handle_h).max(140.0);
        let controls_h =
            clamp_sidebar_controls_height(self.sidebar_controls_height).min(max_controls);
        let list_h = (available - controls_h - handle_h).max(80.0);

        egui::ScrollArea::vertical()
            .id_salt(("camera_library", is_aux))
            .max_height(list_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let group_count = self.library_groups.len();
                for gi in 0..group_count {
                    let cam_ids = self.library_groups[gi].cameras.clone();
                    self.library_group_body(
                        ui,
                        is_aux,
                        gi,
                        &cam_ids,
                        &filter,
                        &active_ids,
                        selected_ptz.as_deref(),
                        dragging_library,
                        &mut lib_drop,
                        &mut select_cam,
                        &mut assign_cam,
                    );
                }
            });

        if let Some((id, g, i)) = lib_drop {
            self.library_move_camera(&id, g, i);
        }
        if let Some(id) = select_cam {
            self.select_camera(&id);
        }
        if let Some(id) = assign_cam {
            self.assign_camera_to_selected_slot(&id, view_idx, is_aux);
        }

        // Drag splitter between camera list and PTZ / Presets.
        let full_w = ui.max_rect().width().min(ui.available_width()).max(1.0);
        let (handle_rect, handle) =
            ui.allocate_exact_size(Vec2::new(full_w, handle_h), Sense::drag());
        let mid_y = handle_rect.center().y;
        ui.painter().hline(
            handle_rect.x_range().shrink(8.0),
            mid_y,
            egui::Stroke::new(
                2.0_f32,
                if handle.hovered() || handle.dragged() {
                    self.accent
                } else {
                    Color32::from_rgb(55, 60, 70)
                },
            ),
        );
        if handle.hovered() || handle.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        if handle.dragged() {
            // Drag up → taller controls; drag down → taller camera list.
            let next = self.sidebar_controls_height - handle.drag_delta().y;
            self.sidebar_controls_height = clamp_sidebar_controls_height(next).min(max_controls);
            self.save_ui_prefs();
        }

        let controls_w = full_w;
        ui.allocate_ui_with_layout(
            Vec2::new(controls_w, controls_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_height(controls_h);
                ui.set_max_height(controls_h);
                egui::ScrollArea::vertical()
                    .id_salt(("sidebar_controls", is_aux))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.sidebar_ptz_panel(ui);
                    });
            },
        );
    }

    fn library_group_body(
        &mut self,
        ui: &mut egui::Ui,
        is_aux: bool,
        gi: usize,
        cam_ids: &[String],
        filter: &str,
        active_ids: &[String],
        selected_ptz: Option<&str>,
        dragging_library: bool,
        lib_drop: &mut Option<(String, usize, usize)>,
        select_cam: &mut Option<String>,
        assign_cam: &mut Option<String>,
    ) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut visible: Vec<(usize, String, String, bool, bool)> = Vec::new();
        for (ci, id) in cam_ids.iter().enumerate() {
            let Some(cam) = self.camera_by_id(id) else {
                continue;
            };
            if !filter.is_empty()
                && !cam.name.to_ascii_lowercase().contains(filter)
                && !cam.id.to_ascii_lowercase().contains(filter)
            {
                continue;
            }
            visible.push((
                ci,
                cam.id.clone(),
                cam.name.clone(),
                active_ids.contains(&cam.id),
                cam.ptz.is_some(),
            ));
        }

        if visible.is_empty() {
            let (rect, drop_resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
            ui.painter().text(
                rect.left_center() + Vec2::new(6.0, 0.0),
                egui::Align2::LEFT_CENTER,
                if filter.is_empty() {
                    "Drop cameras here"
                } else {
                    "No matches"
                },
                self.scaled_font(12.0),
                Color32::from_rgb(120, 125, 135),
            );
            let hovering = drop_resp.dnd_hover_payload::<DragPayload>().is_some()
                || (drop_resp.contains_pointer()
                    && matches!(&self.cross_drag, Some(DragPayload::FromLibrary(_))));
            if hovering {
                ui.painter().rect_stroke(
                    rect,
                    2.0,
                    egui::Stroke::new(1.5_f32, self.accent),
                    egui::StrokeKind::Inside,
                );
            }
            if let Some(payload) = drop_resp.dnd_release_payload::<DragPayload>() {
                if let DragPayload::FromLibrary(id) = (*payload).clone() {
                    *lib_drop = Some((id, gi, cam_ids.len()));
                    self.cross_drag = None;
                }
            } else if drop_resp.contains_pointer() && ui.input(|i| i.pointer.primary_released()) {
                if let Some(DragPayload::FromLibrary(id)) = self.cross_drag.take() {
                    *lib_drop = Some((id, gi, cam_ids.len()));
                }
            }
        }

        for (ci, id, name, on_view, has_ptz) in visible {
            let item_id = Id::new(("lib_cam", is_aux, gi)).with(&id);
            let payload = DragPayload::FromLibrary(id.clone());
            let is_ptz_sel = selected_ptz == Some(id.as_str());
            let accent = self.accent;
            let response = ui.dnd_drag_source(item_id, payload.clone(), |ui| {
                let width = ui.available_width();
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click_and_drag());
                let hovered = resp.hovered();
                if is_ptz_sel {
                    ui.painter().rect_filled(
                        rect,
                        8.0,
                        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36),
                    );
                    ui.painter().rect_filled(
                        Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height())),
                        2.0,
                        selection_border(has_ptz),
                    );
                } else if hovered {
                    ui.painter().rect_filled(rect, 8.0, theme::ROW_HOVER);
                }
                let dot = if on_view {
                    accent
                } else {
                    Color32::from_rgb(72, 78, 88)
                };
                ui.painter()
                    .circle_filled(egui::pos2(rect.min.x + 12.0, rect.center().y), 3.4, dot);
                let color = if is_ptz_sel {
                    selection_border(has_ptz)
                } else if on_view {
                    super::settings::mix_rgb(accent, Color32::from_rgb(220, 226, 234), 0.45)
                } else {
                    theme::TEXT
                };
                let text_right = if has_ptz {
                    rect.max.x - 22.0
                } else {
                    rect.max.x - 8.0
                };
                ui.painter()
                    .with_clip_rect(Rect::from_min_max(
                        egui::pos2(rect.min.x + 22.0, rect.min.y),
                        egui::pos2(text_right, rect.max.y),
                    ))
                    .text(
                        egui::pos2(rect.min.x + 22.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        &name,
                        self.scaled_font(13.0),
                        color,
                    );
                if has_ptz {
                    ui.painter().text(
                        egui::pos2(rect.max.x - 10.0, rect.center().y),
                        egui::Align2::RIGHT_CENTER,
                        icons::CROSSHAIR,
                        self.scaled_font(12.0),
                        theme::MUTED,
                    );
                }
                resp
            });

            let row = &response.response;
            let hovering = row.dnd_hover_payload::<DragPayload>().is_some()
                || (row.contains_pointer()
                    && matches!(
                        &self.cross_drag,
                        Some(DragPayload::FromLibrary(other)) if other != &id
                    ));
            if hovering {
                ui.painter().hline(
                    row.rect.x_range(),
                    row.rect.top(),
                    egui::Stroke::new(2.0_f32, self.accent),
                );
            }
            if let Some(payload) = row.dnd_release_payload::<DragPayload>() {
                if let DragPayload::FromLibrary(drag_id) = (*payload).clone() {
                    if drag_id != id {
                        *lib_drop = Some((drag_id, gi, ci));
                    }
                    self.cross_drag = None;
                }
            } else if row.contains_pointer() && ui.input(|i| i.pointer.primary_released()) {
                if let Some(DragPayload::FromLibrary(drag_id)) = self.cross_drag.clone() {
                    if drag_id != id {
                        *lib_drop = Some((drag_id, gi, ci));
                        self.cross_drag = None;
                    }
                }
            }

            let hover = if has_ptz {
                "Click to select · double-click onto selected slot · drag to reorder"
            } else {
                "Click to select · double-click onto selected slot · drag to reorder"
            };
            let clicked = response.inner.clicked();
            let double = response.inner.double_clicked();
            if response.inner.drag_started() {
                self.cross_drag = Some(payload);
            }
            response.inner.on_hover_text(hover);
            if double {
                *assign_cam = Some(id);
            } else if clicked {
                *select_cam = Some(id);
            }
        }

        if dragging_library && !cam_ids.is_empty() && filter.is_empty() {
            let (rect, drop_resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 10.0), Sense::hover());
            let hovering = drop_resp.dnd_hover_payload::<DragPayload>().is_some()
                || (drop_resp.contains_pointer()
                    && matches!(&self.cross_drag, Some(DragPayload::FromLibrary(_))));
            if hovering {
                ui.painter().hline(
                    rect.x_range(),
                    rect.center().y,
                    egui::Stroke::new(2.0_f32, self.accent),
                );
            }
            if let Some(payload) = drop_resp.dnd_release_payload::<DragPayload>() {
                if let DragPayload::FromLibrary(id) = (*payload).clone() {
                    *lib_drop = Some((id, gi, cam_ids.len()));
                    self.cross_drag = None;
                }
            } else if drop_resp.contains_pointer() && ui.input(|i| i.pointer.primary_released()) {
                if let Some(DragPayload::FromLibrary(id)) = self.cross_drag.take() {
                    *lib_drop = Some((id, gi, cam_ids.len()));
                }
            }
        }
    }

    fn sidebar_ptz_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if theme::chip(
                ui,
                self.sidebar_controls == SidebarControls::Ptz,
                "PTZ",
                self.accent,
            )
            .clicked()
            {
                self.sidebar_controls = SidebarControls::Ptz;
            }
            if theme::chip(
                ui,
                self.sidebar_controls == SidebarControls::Presets,
                "Presets",
                self.accent,
            )
            .clicked()
            {
                self.sidebar_controls = SidebarControls::Presets;
                if let Some(target) = self.active_ptz_target() {
                    self.ptz.fetch_presets(target);
                }
            }
            if let Some(target) = self.active_ptz_target() {
                if matches!(self.ptz.preset_status(&target), PresetListStatus::Idle) {
                    self.ptz.fetch_presets(target.clone());
                }
                if matches!(self.ptz.patrol_status(&target), PatrolListStatus::Idle) {
                    self.ptz.fetch_patrols(target.clone());
                }
                match patrol_choices(
                    &self.ptz.preset_status(&target),
                    &self.ptz.patrol_status(&target),
                ) {
                    None => ui.ctx().request_repaint(),
                    Some(list) if !list.is_empty() => {
                        if theme::chip(
                            ui,
                            self.sidebar_controls == SidebarControls::Patrols,
                            "Patrols",
                            self.accent,
                        )
                        .clicked()
                        {
                            self.sidebar_controls = SidebarControls::Patrols;
                        }
                    }
                    Some(_) => {
                        if self.sidebar_controls == SidebarControls::Patrols {
                            self.sidebar_controls = SidebarControls::Ptz;
                        }
                    }
                }
            } else if self.sidebar_controls == SidebarControls::Patrols {
                self.sidebar_controls = SidebarControls::Ptz;
            }
        });

        let cam_label = self
            .sidebar_ptz_cam
            .as_ref()
            .and_then(|id| self.camera_by_id(id))
            .map(|c| c.name.clone());
        let target = self.active_ptz_target();

        match (&cam_label, &target) {
            (Some(name), Some(_)) => {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(name)
                            .small()
                            .color(Color32::from_rgb(180, 190, 200)),
                    )
                    .truncate(),
                )
                .on_hover_text(name.clone());
            }
            (Some(name), None) => {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(name)
                            .small()
                            .color(Color32::from_rgb(180, 190, 200)),
                    )
                    .truncate(),
                )
                .on_hover_text(name.clone());
                ui.label(
                    egui::RichText::new("No PTZ on this camera")
                        .small()
                        .color(Color32::from_rgb(140, 140, 140)),
                );
                return;
            }
            _ => {
                ui.label(
                    egui::RichText::new("Click a camera to control PTZ")
                        .small()
                        .color(Color32::from_rgb(140, 140, 140)),
                );
                return;
            }
        }

        ui.add_space(4.0);
        match self.sidebar_controls {
            SidebarControls::Ptz => self.sidebar_ptz_pad(ui),
            SidebarControls::Presets => self.sidebar_presets_list(ui),
            SidebarControls::Patrols => self.sidebar_patrols_list(ui),
        }
    }

    fn sidebar_ptz_pad(&mut self, ui: &mut egui::Ui) {
        // Display → UI scale must not affect the PTZ pad; keep default button chrome here.
        {
            let style = ui.style_mut();
            style.text_styles.insert(
                egui::TextStyle::Button,
                egui::FontId::new(16.0, egui::FontFamily::Proportional),
            );
            style.spacing.interact_size = egui::vec2(18.0, 18.0);
            style.spacing.button_padding = egui::vec2(4.0, 2.0);
        }

        let mut pan = 0i32;
        let mut tilt = 0i32;
        let mut zoom = 0i32;
        let mut focus = 0i32;
        let mut home = false;

        let gap = 4.0;
        // Prefer the panel's max rect — available_width can be infinite in some layouts.
        let width = ui
            .max_rect()
            .width()
            .min(ui.available_width())
            .clamp(120.0, 360.0);
        let cell = ((width - gap * 2.0) / 3.0).floor().clamp(34.0, 48.0);
        let font = (cell * 0.42).clamp(14.0, 18.0);
        let pad_w = cell * 3.0 + gap * 2.0;

        let hold = |ui: &mut egui::Ui, label: &str| -> bool {
            let response = ui.add_sized(
                [cell, cell],
                egui::Button::new(egui::RichText::new(label).size(font))
                    .sense(Sense::click_and_drag()),
            );
            let down = response.is_pointer_button_down_on()
                || (response.contains_pointer() && ui.input(|i| i.pointer.primary_down()));
            if down {
                ui.ctx().request_repaint();
            }
            down
        };

        ui.horizontal(|ui| {
            // Never use available_width() here — it's infinite in LTR and add_space(∞)
            // expands the whole side panel to its max.
            let inset = ((width - pad_w) * 0.5).max(0.0);
            if inset > 0.0 && inset.is_finite() {
                ui.add_space(inset);
            }
            egui::Grid::new("ptz_pad")
                .min_col_width(cell)
                .max_col_width(cell)
                .spacing([gap, gap])
                .show(ui, |ui| {
                    if hold(ui, icons::ARROW_UP_LEFT) {
                        pan = -PTZ_MOVE_SPEED;
                        tilt = PTZ_MOVE_SPEED;
                    }
                    if hold(ui, icons::ARROW_UP) {
                        tilt = PTZ_MOVE_SPEED;
                    }
                    if hold(ui, icons::ARROW_UP_RIGHT) {
                        pan = PTZ_MOVE_SPEED;
                        tilt = PTZ_MOVE_SPEED;
                    }
                    ui.end_row();

                    if hold(ui, icons::ARROW_LEFT) {
                        pan = -PTZ_MOVE_SPEED;
                    }
                    if ui
                        .add_sized(
                            [cell, cell],
                            egui::Button::new(egui::RichText::new(icons::HOUSE).size(font)),
                        )
                        .on_hover_text("Home")
                        .clicked()
                    {
                        home = true;
                    }
                    if hold(ui, icons::ARROW_RIGHT) {
                        pan = PTZ_MOVE_SPEED;
                    }
                    ui.end_row();

                    if hold(ui, icons::ARROW_DOWN_LEFT) {
                        pan = -PTZ_MOVE_SPEED;
                        tilt = -PTZ_MOVE_SPEED;
                    }
                    if hold(ui, icons::ARROW_DOWN) {
                        tilt = -PTZ_MOVE_SPEED;
                    }
                    if hold(ui, icons::ARROW_DOWN_RIGHT) {
                        pan = PTZ_MOVE_SPEED;
                        tilt = -PTZ_MOVE_SPEED;
                    }
                    ui.end_row();

                    if hold(ui, icons::MAGNIFYING_GLASS_MINUS) {
                        zoom = -PTZ_ZOOM_SPEED;
                    }
                    let (zoom_rect, _) = ui.allocate_exact_size(Vec2::splat(cell), Sense::hover());
                    ui.painter().text(
                        zoom_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Zoom",
                        egui::FontId::proportional(11.0),
                        Color32::from_rgb(150, 150, 150),
                    );
                    if hold(ui, icons::MAGNIFYING_GLASS_PLUS) {
                        zoom = PTZ_ZOOM_SPEED;
                    }
                    ui.end_row();

                    if hold(ui, "F−") {
                        focus = -PTZ_ZOOM_SPEED;
                    }
                    let (focus_rect, _) = ui.allocate_exact_size(Vec2::splat(cell), Sense::hover());
                    ui.painter().text(
                        focus_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Focus",
                        egui::FontId::proportional(11.0),
                        Color32::from_rgb(150, 150, 150),
                    );
                    if hold(ui, "F+") {
                        focus = PTZ_ZOOM_SPEED;
                    }
                    ui.end_row();
                });
        });

        if home {
            if let Some(target) = self.active_ptz_target() {
                self.ptz_stop();
                self.ptz.home(target);
            }
        }

        let held = PtzVector {
            pan,
            tilt,
            zoom,
            focus,
        };
        let pad_id = ui.id().with("ptz_pad_hold");
        let was_holding = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(pad_id).unwrap_or(false));
        if !held.is_stop() {
            self.apply_ptz_vector(held);
            ui.ctx().data_mut(|d| d.insert_temp(pad_id, true));
            ui.ctx().request_repaint();
        } else if was_holding {
            self.apply_ptz_vector(PtzVector::STOP);
            ui.ctx().data_mut(|d| d.insert_temp(pad_id, false));
        }
    }

    #[allow(dead_code)] // Hidden: parkaction toggle is unreliable on our NVRs.
    fn sidebar_park_action(&mut self, ui: &mut egui::Ui) {
        let Some(target) = self.active_ptz_target() else {
            return;
        };

        ui.horizontal(|ui| {
            if ui
                .small_button(icons::ARROW_CLOCKWISE)
                .on_hover_text("Refresh park action")
                .clicked()
            {
                self.ptz.refresh_park_action(target.clone());
            }
            match self.ptz.park_status(&target) {
                ParkActionStatus::Idle => {
                    self.ptz.fetch_park_action(target.clone());
                    ui.label(
                        egui::RichText::new("Park…")
                            .small()
                            .color(Color32::from_rgb(160, 160, 160)),
                    );
                }
                ParkActionStatus::Loading => {
                    ui.ctx().request_repaint();
                    ui.label(
                        egui::RichText::new("Park…")
                            .small()
                            .color(Color32::from_rgb(160, 160, 160)),
                    );
                }
                ParkActionStatus::Error(_) | ParkActionStatus::Ready(_) => {}
            }
        });

        // Full-width controls must stay in the vertical layout — inside a
        // horizontal row `available_width()` is infinite and blows the side panel
        // out to its max.
        match self.ptz.park_status(&target) {
            ParkActionStatus::Idle | ParkActionStatus::Loading => {}
            ParkActionStatus::Error(err) => {
                if ui
                    .add_sized(
                        [ui.available_width(), 0.0],
                        egui::Button::new(
                            egui::RichText::new("Park ?").color(Color32::from_rgb(255, 160, 120)),
                        ),
                    )
                    .on_hover_text(err)
                    .clicked()
                {
                    self.ptz.refresh_park_action(target.clone());
                }
            }
            ParkActionStatus::Ready(park) => {
                let (label, color) = if park.enabled {
                    ("Park On", Color32::from_rgb(140, 210, 150))
                } else {
                    ("Park Off", Color32::from_rgb(180, 180, 180))
                };
                let hint = park_action_hint(&park);
                if ui
                    .add_sized(
                        [ui.available_width(), 0.0],
                        egui::Button::new(egui::RichText::new(label).color(color)),
                    )
                    .on_hover_text(format!(
                        "{hint}\nClick to {}",
                        if park.enabled { "disable" } else { "enable" }
                    ))
                    .clicked()
                {
                    self.ptz.set_park_enabled(target.clone(), !park.enabled);
                }
                ui.label(
                    egui::RichText::new(hint)
                        .small()
                        .color(Color32::from_rgb(140, 150, 160)),
                );
            }
        }
    }

    fn sidebar_presets_list(&mut self, ui: &mut egui::Ui) {
        let Some(target) = self.active_ptz_target() else {
            return;
        };

        ui.horizontal(|ui| {
            if ui
                .small_button(icons::ARROW_CLOCKWISE)
                .on_hover_text("Refresh presets from camera")
                .clicked()
            {
                self.ptz.refresh_presets(target.clone());
            }
            match self.ptz.preset_status(&target) {
                PresetListStatus::Idle => {
                    self.ptz.fetch_presets(target.clone());
                    ui.label(
                        egui::RichText::new("Loading…")
                            .small()
                            .color(Color32::from_rgb(160, 160, 160)),
                    );
                }
                PresetListStatus::Loading => {
                    ui.ctx().request_repaint();
                    ui.label(
                        egui::RichText::new("Loading…")
                            .small()
                            .color(Color32::from_rgb(160, 160, 160)),
                    );
                }
                PresetListStatus::Error(err) => {
                    ui.label(
                        egui::RichText::new(err)
                            .small()
                            .color(Color32::from_rgb(255, 140, 120)),
                    );
                }
                PresetListStatus::Ready(list) => {
                    let n = list
                        .iter()
                        .filter(|p| call_patrol_number(&p.name).is_none())
                        .count();
                    ui.label(
                        egui::RichText::new(format!("{n} presets"))
                            .small()
                            .color(Color32::from_rgb(140, 160, 140)),
                    );
                }
            }
        });

        let status = self.ptz.preset_status(&target);
        let PresetListStatus::Ready(presets) = status else {
            return;
        };

        if presets.is_empty() {
            ui.label(
                egui::RichText::new("No enabled presets on camera")
                    .small()
                    .color(Color32::from_rgb(140, 140, 140)),
            );
            return;
        }

        egui::ScrollArea::vertical()
            .id_salt("ptz_presets")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for preset in &presets {
                    if call_patrol_number(&preset.name).is_some() {
                        continue;
                    }
                    if sidebar_list_row(ui, &preset.name, self.accent) {
                        if let Some(t) = self.active_ptz_target() {
                            self.ptz_stop();
                            self.ptz.goto_preset(t, preset.id);
                        }
                    }
                }
            });
    }

    fn sidebar_patrols_list(&mut self, ui: &mut egui::Ui) {
        let Some(target) = self.active_ptz_target() else {
            return;
        };

        ui.horizontal(|ui| {
            if ui
                .small_button(icons::ARROW_CLOCKWISE)
                .on_hover_text("Refresh patrols from camera")
                .clicked()
            {
                self.ptz.refresh_presets(target.clone());
                self.ptz.refresh_patrols(target.clone());
            }
            match patrol_choices(
                &self.ptz.preset_status(&target),
                &self.ptz.patrol_status(&target),
            ) {
                None => {
                    if matches!(self.ptz.preset_status(&target), PresetListStatus::Idle) {
                        self.ptz.fetch_presets(target.clone());
                    }
                    if matches!(self.ptz.patrol_status(&target), PatrolListStatus::Idle) {
                        self.ptz.fetch_patrols(target.clone());
                    }
                    ui.ctx().request_repaint();
                    ui.label(
                        egui::RichText::new("Loading…")
                            .small()
                            .color(Color32::from_rgb(160, 160, 160)),
                    );
                }
                Some(list) => {
                    ui.label(
                        egui::RichText::new(format!("{} patrols", list.len()))
                            .small()
                            .color(Color32::from_rgb(140, 160, 140)),
                    );
                }
            }
        });

        let Some(patrols) = patrol_choices(
            &self.ptz.preset_status(&target),
            &self.ptz.patrol_status(&target),
        ) else {
            return;
        };

        if patrols.is_empty() {
            if let PatrolListStatus::Error(err) = self.ptz.patrol_status(&target) {
                ui.label(
                    egui::RichText::new(err)
                        .small()
                        .color(Color32::from_rgb(255, 140, 120)),
                );
            } else {
                ui.label(
                    egui::RichText::new("No configured patrols on camera")
                        .small()
                        .color(Color32::from_rgb(140, 140, 140)),
                );
            }
            return;
        }

        egui::ScrollArea::vertical()
            .id_salt("ptz_patrols")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for patrol in &patrols {
                    if sidebar_list_row(ui, &patrol.name, self.accent) {
                        if let Some(t) = self.active_ptz_target() {
                            self.ptz_stop();
                            if let Some(preset) = patrol.preset_id {
                                self.ptz.goto_preset(t, preset);
                            } else {
                                self.ptz.start_patrol(t, patrol.id);
                            }
                        }
                    }
                }
            });
    }

    pub(super) fn update_dialog(&mut self, ctx: &egui::Context) {
        if matches!(self.update_banner, UpdateBanner::Hidden) {
            return;
        }

        let title = match &self.update_banner {
            UpdateBanner::Offer(offer) => format!("Update to {}", offer.version),
            UpdateBanner::Downloading { version } => format!("Downloading {version}"),
            UpdateBanner::Failed { .. } => "Update failed".into(),
            UpdateBanner::Hidden => return,
        };

        let mut open = true;
        egui::Window::new(title)
            .id(Id::new("update_dialog"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(420.0)
            .show(ctx, |ui| match self.update_banner.clone() {
                UpdateBanner::Hidden => {}
                UpdateBanner::Offer(offer) => {
                    ui.label(
                        egui::RichText::new(format!(
                            "A new version ({}) is available.",
                            offer.version
                        ))
                        .color(Color32::from_rgb(220, 200, 120)),
                    );
                    if !offer.changelog.is_empty() {
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new("What's new").strong());
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical()
                            .id_salt("update_changelog")
                            .max_height(220.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(&offer.changelog)
                                        .color(Color32::from_rgb(190, 195, 205)),
                                );
                            });
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Update").clicked() {
                            self.start_update_download();
                        }
                        if ui.button("Later").clicked() {
                            self.update_later = true;
                            self.update_banner = UpdateBanner::Hidden;
                        }
                        if ui.button("Skip this version").clicked() {
                            self.skip_this_update();
                        }
                    });
                }
                UpdateBanner::Downloading { version } => {
                    let bytes = self
                        .update_progress
                        .load(std::sync::atomic::Ordering::Relaxed);
                    ui.label(format!(
                        "Downloading {version}… {}",
                        format_download_bytes(bytes)
                    ));
                }
                UpdateBanner::Failed { message } => {
                    ui.colored_label(
                        Color32::from_rgb(255, 160, 120),
                        format!("Update failed: {message}"),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Retry").clicked() {
                            self.start_update_download();
                        }
                        if ui.button("Dismiss").clicked() {
                            self.update_later = true;
                            self.update_banner = UpdateBanner::Hidden;
                        }
                    });
                }
            });

        if !open {
            match &self.update_banner {
                UpdateBanner::Downloading { .. } => {
                    // Keep dialog open while download runs.
                }
                UpdateBanner::Offer(_) | UpdateBanner::Failed { .. } => {
                    self.update_later = true;
                    self.update_banner = UpdateBanner::Hidden;
                }
                UpdateBanner::Hidden => {}
            }
        }
    }

    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui) {
        self.stats.refresh_if_due(false);
        let streams = if self.paused {
            0
        } else {
            self.view_camera_ids().len()
        };
        let view_name = self.views.active_view().name.clone();
        let layout = self.active_layout().label();
        let text = self.stats.summary_line(streams, &view_name, layout);

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(text)
                    .monospace()
                    .size(12.0)
                    .color(theme::MUTED),
            );
            if self.paused {
                ui.separator();
                ui.colored_label(Color32::from_rgb(255, 180, 80), "background pause");
            }
            if self.debug_overlay {
                ui.separator();
                ui.label(
                    egui::RichText::new(format!(
                        "UI {:.0}fps  tex {:.0}/s {:.1}MiB/s  clone {:.0}/s",
                        self.ui_perf.ui_fps,
                        self.ui_perf.upload_fps,
                        self.ui_perf.upload_mbps,
                        self.ui_perf.clone_fps,
                    ))
                    .monospace()
                    .size(12.0)
                    .color(Color32::from_rgb(120, 220, 160)),
                );
            }
        });
    }
    pub(super) fn refresh_debug(&mut self) {
        // Always sample/write hitch stats (overlay only controls the on-screen panel).
        if self.last_debug_sample.elapsed() < std::time::Duration::from_millis(2000) {
            return;
        }
        self.ui_perf.sample_rates();
        self.debug_rows = self.streams.debug_snapshot();
        self.last_debug_sample = Instant::now();
        self.log_codec_mix();

        let gap_max = self
            .debug_rows
            .iter()
            .map(|r| r.emit_gap_max_ms)
            .max()
            .unwrap_or(0);
        let sum_fps: f32 = self.debug_rows.iter().map(|r| r.fps).sum();
        let sum_stale: f32 = self.debug_rows.iter().map(|r| r.stale_fps).sum();
        let sum_drop_rate: f32 = self.debug_rows.iter().map(|r| r.drop_rate_fps).sum();
        let sum_drop_delta: f32 = self.debug_rows.iter().map(|r| r.drop_delta_fps).sum();
        let sum_in: f32 = self.debug_rows.iter().map(|r| r.samples_in_fps).sum();

        if self.debug_overlay {
            info!(
                ui_fps = format!("{:.1}", self.ui_perf.ui_fps),
                ui_dt_max_ms = self.ui_perf.reported_frame_dt_max_ms,
                tex_fps = format!("{:.1}", self.ui_perf.upload_fps),
                tex_skip_fps = format!("{:.1}", self.ui_perf.skip_fps),
                tex_upload_us = format!("{:.0}", self.ui_perf.avg_upload_us),
                tex_upload_us_max = self.ui_perf.reported_upload_us_max,
                tex_pass_us_max = self.ui_perf.reported_tex_pass_us_max,
                decode_fps = format!("{sum_fps:.1}"),
                in_fps = format!("{sum_in:.1}"),
                stale_fps = format!("{sum_stale:.1}"),
                drop_rate_fps = format!("{sum_drop_rate:.1}"),
                drop_delta_fps = format!("{sum_drop_delta:.1}"),
                emit_gap_max_ms = gap_max,
                layout = self.active_layout().as_str(),
                hd = self.hd,
                view = %self.views.active_view().name,
                "stutter sample"
            );
            log_stream_debug_rows(&self.debug_rows);
        }
        if self.stutter_log_file {
            self.append_stutter_stats_file();
        }
        self.last_debug_log = Instant::now();
    }

    fn log_codec_mix(&mut self) {
        if self.last_codec_log.elapsed() < std::time::Duration::from_secs(10) {
            return;
        }
        self.last_codec_log = Instant::now();
        let (h264, h265, sw_h265) = crate::stream::StreamManager::codec_mix(&self.debug_rows);
        if h264 + h265 == 0 {
            return;
        }
        info!(
            h264,
            h265,
            sw_h265,
            decode = crate::gst_link::DecodeBackend::resolve(self.decode_backend).as_str(),
            low_perf = self.low_perf,
            "codec mix"
        );
        if sw_h265 >= 4 && !self.warned_sw_h265 {
            self.warned_sw_h265 = true;
            warn!(
                sw_h265,
                "software H.265 decode is CPU-heavy; NVDEC or H.264 substreams use less CPU"
            );
        }
        if sw_h265 < 4 {
            self.warned_sw_h265 = false;
        }
    }

    fn append_stutter_stats_file(&self) {
        use std::io::Write;
        use std::time::{SystemTime, UNIX_EPOCH};
        let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.stutter_log_path)
        else {
            return;
        };
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(
            f,
            "=== unix={secs} view={} layout={} hd={} ui_fps={:.1} ui_dt_max_ms={} tex_fps={:.1} tex_skip={:.1} upload_us_avg={:.0} upload_us_max={} tex_pass_us_max={} ===",
            self.views.active_view().name,
            self.active_layout().as_str(),
            self.hd,
            self.ui_perf.ui_fps,
            self.ui_perf.reported_frame_dt_max_ms,
            self.ui_perf.upload_fps,
            self.ui_perf.skip_fps,
            self.ui_perf.avg_upload_us,
            self.ui_perf.reported_upload_us_max,
            self.ui_perf.reported_tex_pass_us_max,
        );
        for row in &self.debug_rows {
            let _ = writeln!(
                f,
                "  {id} run={run} {codec} native={nw}x{nh} {w}x{h} tier={tw}@{tf} out={out:.1} in={inn:.1} stale={st:.1} drop_rate={dr:.1} drop_delta={dd:.1} drop_key={dk:.1} gap_ms={gap} copy_us={cu:.0} dec={dec}",
                id = row.id,
                run = row.running,
                codec = if row.codec.is_empty() { "?" } else { row.codec.as_str() },
                nw = row.native_width,
                nh = row.native_height,
                w = row.width,
                h = row.height,
                tw = row.max_width,
                tf = row.max_fps,
                out = row.fps,
                inn = row.samples_in_fps,
                st = row.stale_fps,
                dr = row.drop_rate_fps,
                dd = row.drop_delta_fps,
                dk = row.drop_key_fps,
                gap = row.emit_gap_max_ms,
                cu = row.avg_copy_us,
                dec = if row.decoder.is_empty() {
                    "?"
                } else {
                    row.decoder.as_str()
                },
            );
        }
    }

    pub(super) fn draw_debug_panel(&mut self, ctx: &egui::Context) {
        if !self.debug_overlay {
            return;
        }
        self.stats.refresh_if_due(false);

        let rows = self.debug_rows.clone();
        let live = rows.iter().filter(|r| r.running && r.error.is_none()).count();
        let errors = rows.iter().filter(|r| r.error.is_some()).count();
        let sum_fps: f32 = rows.iter().map(|r| r.fps).sum();

        let mut open = self.debug_overlay;
        let max_h = (ctx.screen_rect().height() - 24.0).max(280.0);
        egui::Window::new("Performance monitor")
            .id(egui::Id::new("performance_monitor"))
            .open(&mut open)
            .default_width(1100.0)
            .default_height(400.0)
            .min_width(640.0)
            .min_height(280.0)
            .max_height(max_h)
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    let spacing = ui.spacing().item_spacing.x;
                    let gpu_w = 340.0;
                    let left_w = (ui.available_width() - gpu_w - spacing).max(220.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(left_w, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                        ui.horizontal_wrapped(|ui| {
                            perf_chip(
                                ui,
                                "UI",
                                &format!("{:.0} fps", self.ui_perf.ui_fps),
                                fps_color(self.ui_perf.ui_fps, 30.0),
                            );
                            perf_chip(
                                ui,
                                "Streams",
                                &format!("{live}/{}", rows.len()),
                                if errors > 0 {
                                    PERF_BAD
                                } else if live < rows.len() {
                                    PERF_WARN
                                } else {
                                    PERF_OK
                                },
                            );
                            perf_chip(
                                ui,
                                "Displayed",
                                &format!("{sum_fps:.0} fps"),
                                PERF_OK,
                            );
                            perf_chip(
                                ui,
                                "CPU",
                                &format!("{:.0}%", self.stats.cpu_pct),
                                load_color(self.stats.cpu_pct),
                            );
                            perf_chip(
                                ui,
                                "App CPU",
                                &format!("{:.0}%", self.stats.process_cpu_pct),
                                load_color(self.stats.process_cpu_pct),
                            );
                            perf_chip(
                                ui,
                                "RAM",
                                &fmt_gib_pair(self.stats.mem_used_gb, self.stats.mem_total_gb),
                                load_color(mem_pct(self.stats.mem_used_gb, self.stats.mem_total_gb)),
                            );
                            perf_chip(
                                ui,
                                "CPU temp",
                                &fmt_temp(self.stats.cpu_temp_c),
                                temp_color(self.stats.cpu_temp_c),
                            )
                            .on_hover_text(
                                "CPU temperature. On Windows this needs a sensor source such as HWiNFO.",
                            );
                        });
                        },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(gpu_w, 58.0),
                        egui::Layout::left_to_right(egui::Align::TOP),
                        |ui| {
                            perf_chip(
                                ui,
                                "GPU",
                                &fmt_opt_pct(self.stats.gpu_pct),
                                self.stats.gpu_pct.map(load_color).unwrap_or(theme::MUTED),
                            );
                            perf_chip(
                                ui,
                                "VRAM",
                                &fmt_opt_gib_pair(self.stats.vram_used_gb, self.stats.vram_total_gb),
                                match (self.stats.vram_used_gb, self.stats.vram_total_gb) {
                                    (Some(used), Some(total)) => load_color(mem_pct(used, total)),
                                    _ => theme::MUTED,
                                },
                            );
                            perf_chip(
                                ui,
                                "GPU temp",
                                &fmt_temp(self.stats.gpu_temp_c),
                                temp_color(self.stats.gpu_temp_c),
                            )
                            .on_hover_text("GPU temperature");
                        },
                    );
                });

                if errors > 0 {
                    ui.colored_label(
                        PERF_BAD,
                        format!("{errors} camera{} reporting an error.", if errors == 1 { "" } else { "s" }),
                    );
                }

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                // Keep the table inside the current window height so the dialog cannot grow every frame.
                let footer_h = 32.0;
                let table_h = (ui.available_height() - footer_h).max(80.0);
                egui::ScrollArea::both()
                    .id_salt("perf_table")
                    .auto_shrink([false, false])
                    .max_height(table_h)
                    .show(ui, |ui| {
                        egui::Grid::new("perf_grid")
                            .striped(true)
                            .min_col_width(44.0)
                            .spacing([8.0, 6.0])
                            .show(ui, |ui| {
                                for heading in [
                                    "Camera",
                                    "Status",
                                    "Codec",
                                    "Decoder",
                                    "Size",
                                    "Displayed",
                                    "Incoming",
                                    "Stale",
                                    "FPS cap",
                                    "Keyframe wait",
                                    "Gap",
                                    "Copy",
                                ] {
                                    ui.label(
                                        egui::RichText::new(heading)
                                            .small()
                                            .strong()
                                            .color(theme::MUTED),
                                    );
                                }
                                ui.end_row();

                                for row in &rows {
                                    let status = if row.error.is_some() {
                                        ("Error", PERF_BAD)
                                    } else if row.running {
                                        ("Live", PERF_OK)
                                    } else {
                                        ("Stopped", PERF_WARN)
                                    };
                                    ui.label(egui::RichText::new(&row.id).color(theme::TEXT));
                                    ui.colored_label(status.1, status.0)
                                        .on_hover_text(row.error.as_deref().unwrap_or("Streaming"));
                                    let codec = if row.codec.is_empty() {
                                        "?"
                                    } else {
                                        row.codec.as_str()
                                    };
                                    ui.colored_label(codec_color(codec), codec);
                                    ui.label(
                                        egui::RichText::new(if row.decoder.is_empty() {
                                            "—"
                                        } else {
                                            row.decoder.as_str()
                                        })
                                        .small()
                                        .color(theme::MUTED),
                                    );
                                    let size = if row.native_width > 0 {
                                        format!(
                                            "{}×{} → {}×{}",
                                            row.native_width, row.native_height, row.width, row.height
                                        )
                                    } else if row.width > 0 {
                                        format!("{}×{}", row.width, row.height)
                                    } else {
                                        "—".into()
                                    };
                                    ui.label(
                                        egui::RichText::new(size)
                                            .small()
                                            .color(theme::MUTED),
                                    );
                                    ui.colored_label(
                                        fps_vs_target(row.fps, row.max_fps, row.running),
                                        format!("{:.1}", row.fps),
                                    );
                                    ui.label(format!("{:.1}", row.samples_in_fps));
                                    ui.colored_label(
                                        rate_warn(row.stale_fps, 1.0, 3.0),
                                        format!("{:.1}", row.stale_fps),
                                    );
                                    ui.colored_label(
                                        rate_warn(row.drop_rate_fps, 2.0, 6.0),
                                        format!("{:.1}", row.drop_rate_fps),
                                    );
                                    ui.colored_label(
                                        rate_warn(row.drop_key_fps.max(row.drop_delta_fps), 0.5, 2.0),
                                        format!("{:.1}", row.drop_key_fps.max(row.drop_delta_fps)),
                                    );
                                    ui.colored_label(
                                        gap_color(row.emit_gap_max_ms),
                                        format!("{} ms", row.emit_gap_max_ms),
                                    );
                                    ui.colored_label(
                                        copy_color(row.avg_copy_us),
                                        format!("{:.0} µs", row.avg_copy_us),
                                    );
                                    ui.end_row();
                                }
                            });
                    });

                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(format!(
                        "Texture upload {:.0}/s · skip {:.0}/s · copy {:.0} µs · UI hitch {} ms",
                        self.ui_perf.upload_fps,
                        self.ui_perf.skip_fps,
                        self.ui_perf.avg_upload_us,
                        self.ui_perf.reported_frame_dt_max_ms,
                    ))
                    .small()
                    .color(theme::MUTED),
                );
            });
        self.debug_overlay = open;
    }

    pub(super) fn draw_log_panel(&mut self, ctx: &egui::Context) {
        if !self.show_log {
            return;
        }

        let (gen, lines) = self.log_buffer.snapshot();
        if gen != self.log_view_generation {
            self.log_view_generation = gen;
            self.log_view_lines = lines;
        }

        let mut open = self.show_log;
        egui::Window::new("📋 Log")
            .open(&mut open)
            .default_width(720.0)
            .default_height(320.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Clear").clicked() {
                        self.log_buffer.clear();
                        self.log_view_lines.clear();
                        self.log_view_generation = self.log_view_generation.wrapping_add(1);
                    }
                    ui.checkbox(&mut self.log_auto_scroll, "Auto-scroll");
                    ui.label(
                        egui::RichText::new(format!("{} lines", self.log_view_lines.len()))
                            .weak()
                            .small(),
                    );
                });
                ui.separator();

                let text = self.log_view_lines.join("\n");
                egui::ScrollArea::vertical()
                    .stick_to_bottom(self.log_auto_scroll)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(if text.is_empty() {
                                    "(no log lines yet)".into()
                                } else {
                                    text
                                })
                                .monospace()
                                .size(12.0),
                            )
                            .selectable(true),
                        );
                    });
            });
        self.show_log = open;

        // Keep refreshing while open so new log lines appear without waiting for other UI events.
        if self.show_log {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    pub(super) fn paint_cell_contents(
        &self,
        ui: &mut egui::Ui,
        cam: &CameraConfig,
        cell: Rect,
        hovered: bool,
        selected: bool,
    ) {
        self.paint_cell_contents_for_stream(ui, cam, &cam.id, cell, hovered, selected);
    }

    pub(super) fn paint_cell_contents_for_stream(
        &self,
        ui: &mut egui::Ui,
        cam: &CameraConfig,
        stream_id: &str,
        cell: Rect,
        hovered: bool,
        selected: bool,
    ) {
        ui.painter()
            .rect_filled(cell, 0.0, Color32::from_rgb(12, 14, 18));

        let hd_live = self.streams.has_live_frame(stream_id);
        let sub_live = self.streams.has_live_frame(&cam.id);
        let live = hd_live || sub_live;
        let tex_id = if self.textures.contains_key(stream_id) {
            stream_id
        } else {
            cam.id.as_str()
        };
        let reconnecting = !live
            && (self.streams.is_reconnecting(stream_id) || self.streams.is_reconnecting(&cam.id));
        let err = if live {
            None
        } else {
            self.streams
                .error(stream_id)
                .or_else(|| self.streams.error(&cam.id))
        };
        let waiting = !live
            && (self.streams.is_running(stream_id) || self.streams.is_running(&cam.id));
        let has_tex = self.textures.contains_key(tex_id);
        let offline = !has_tex || !live || err.is_some() || reconnecting;

        if let Some(tex) = self.textures.get(tex_id) {
            let size = tex.size_vec2();
            let aspect = if size.y > 0.0 {
                size.x / size.y
            } else {
                16.0 / 9.0
            };
            let draw = fitted_rect(cell, aspect, self.fit);
            let painter = ui.painter().with_clip_rect(cell);
            let tint = if live && err.is_none() && !reconnecting {
                Color32::WHITE
            } else {
                // Hold last good frame dimmed while reconnecting / waiting for keyframe.
                Color32::from_rgb(160, 160, 160)
            };
            if let Some(gpu) = tex.gpu.as_ref() {
                painter.add(egui::PaintCallback {
                    rect: draw,
                    callback: crate::cuda_gl::paint_callback(gpu.texture, tint),
                });
            } else if let Some(id) = tex.texture_id() {
                painter.image(
                    id,
                    draw,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    tint,
                );
            }
        }

        let status = if self.paused {
            Some("Paused")
        } else if reconnecting || err.is_some() {
            // Keep the banner short — never paint the raw GStreamer error string.
            Some("Reconnecting…")
        } else if waiting || (has_tex && !live) {
            Some("Connecting…")
        } else if !has_tex {
            Some("Offline")
        } else {
            None
        };
        if let Some(msg) = status {
            ui.painter().text(
                cell.center(),
                egui::Align2::CENTER_CENTER,
                msg,
                self.scaled_font(11.0),
                Color32::from_rgb(190, 195, 205),
            );
        }

        // Always show the name on offline / reconnecting cells; otherwise on hover/select.
        if hovered || selected || offline || self.paused {
            let bar_h = 24.0;
            let bar = Rect::from_min_max(egui::pos2(cell.min.x, cell.max.y - bar_h), cell.max);
            ui.painter()
                .rect_filled(bar, 0.0, Color32::from_rgba_unmultiplied(6, 8, 12, 188));
            let label = if selected && cam.ptz.is_some() {
                format!("{}  {}", cam.name, icons::CROSSHAIR)
            } else {
                cam.name.clone()
            };
            ui.painter().text(
                bar.left_center() + Vec2::new(10.0, 0.0),
                egui::Align2::LEFT_CENTER,
                label,
                self.scaled_font(12.5),
                if selected {
                    selection_border(cam.ptz.is_some())
                } else {
                    Color32::WHITE
                },
            );
        }
    }

    pub(super) fn paint_monitor(
        &mut self,
        ui: &mut egui::Ui,
        full: Rect,
        view_idx: usize,
        fullscreen_slot: Option<usize>,
        is_aux: bool,
    ) {
        if let Some(slot_idx) = fullscreen_slot {
            let cam_id = self
                .views
                .view(view_idx)
                .slots
                .get(slot_idx)
                .cloned()
                .flatten();
            if let Some(id) = cam_id {
                if let Some(cam) = self.camera_by_id(&id).cloned() {
                    let screen_focused = ui.ctx().input(|i| i.focused);
                    let selected = self.show_ptz_selection_here(is_aux, screen_focused)
                        && self.sidebar_ptz_cam.as_deref() == Some(cam.id.as_str());
                    let response =
                        ui.interact(full, Id::new(("fs", view_idx, is_aux)), Sense::click());
                    let fs_id = super::fullscreen_stream_id(&cam.id);
                    self.paint_cell_contents_for_stream(
                        ui,
                        &cam,
                        &fs_id,
                        full,
                        response.hovered(),
                        selected,
                    );
                    if response.clicked() {
                        self.select_camera(&cam.id);
                    }
                    if response.double_clicked() || response.secondary_clicked() {
                        if is_aux {
                            self.exit_aux_fullscreen();
                        } else {
                            self.exit_fullscreen();
                        }
                    }
                }
            } else if is_aux {
                self.exit_aux_fullscreen();
            } else {
                self.exit_fullscreen();
            }
            return;
        }
        self.draw_grid(ui, full, view_idx, is_aux);
    }

    pub(super) fn show_aux_window(&mut self, ctx: &egui::Context) {
        if !self.aux_open {
            self.aux_focused = false;
            self.last_ptz_screen_aux = false;
            self.aux_pointer_down = false;
            return;
        }
        self.clamp_aux_view();
        let mut close = false;
        let title = crate::config::app_screen_title(&self.app_name, Some(2));
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("citadel_aux_screen"),
            egui::ViewportBuilder::default()
                .with_app_id(crate::config::LINUX_CONFIG_DIR)
                .with_title(title.clone())
                .with_inner_size([1280.0, 720.0])
                .with_fullscreen(self.aux_window_fullscreen),
            |ctx, _class| {
                self.apply_accent_visuals(ctx);
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
                self.aux_focused = ctx.input(|i| i.focused);
                if self.aux_focused {
                    self.last_ptz_screen_aux = true;
                }
                self.aux_pointer_down = ctx.input(|i| i.pointer.primary_down());
                if ctx.input(|i| i.viewport().close_requested()) {
                    close = true;
                }
                if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    if self.pending_gate_confirm {
                        self.pending_gate_confirm = false;
                    } else if self.aux_fullscreen_slot.is_some() {
                        self.exit_aux_fullscreen();
                    } else if self.aux_window_fullscreen {
                        self.aux_window_fullscreen = false;
                    }
                }
                if self.aux_focused {
                    self.handle_window_hotkeys(ctx, true);
                }

                let aux_view = self.aux_view;
                if !self.aux_window_fullscreen {
                    self.aux_fs_toolbar_reveal = false;
                    egui::TopBottomPanel::top("aux_toolbar")
                        .show_separator_line(false)
                        .frame(
                            theme::panel_frame(),
                        )
                        .show(ctx, |ui| {
                            self.toolbar(ui, aux_view, true);
                        });

                    self.show_resizable_camera_sidebar(ctx, aux_view, true, "aux_cameras_side");
                } else if Self::update_fs_toolbar_reveal(&mut self.aux_fs_toolbar_reveal, ctx) {
                    egui::TopBottomPanel::top("aux_toolbar_fs")
                        .show_separator_line(false)
                        .frame(
                            theme::panel_frame(),
                        )
                        .show(ctx, |ui| {
                            self.toolbar(ui, aux_view, true);
                        });
                    ctx.request_repaint();
                } else {
                    ctx.request_repaint();
                }

                egui::CentralPanel::default()
                    .frame(
                        theme::canvas_frame(),
                    )
                    .show(ctx, |ui| {
                        let full = ui.max_rect();
                        if self.paused {
                            ui.centered_and_justified(|ui| {
                                ui.label(
                                    egui::RichText::new("Streams paused while in background")
                                        .size(18.0)
                                        .color(Color32::from_rgb(200, 200, 200)),
                                );
                            });
                            return;
                        }
                        let aux_fs = self.aux_fullscreen_slot;
                        self.paint_monitor(ui, full, aux_view, aux_fs, true);
                    });

                self.draw_clear_slot_dialog(ctx);
                self.draw_gate_confirm_dialog(ctx);
                if self.aux_focused {
                    self.handle_keyboard_grid_nav(ctx, true);
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            },
        );
        if close {
            self.aux_open = false;
            self.aux_focused = false;
            self.last_ptz_screen_aux = false;
        }
    }

    pub(super) fn draw_grid(
        &mut self,
        ui: &mut egui::Ui,
        full: Rect,
        view_idx: usize,
        is_aux: bool,
    ) {
        let layout = self.views.view(view_idx).layout;
        let cols = layout.cols();
        let rows = layout.rows();
        let gap = 0.0;
        let cell_w = (full.width() - gap * (cols as f32 + 1.0)) / cols as f32;
        let cell_h = (full.height() - gap * (rows as f32 + 1.0)) / rows as f32;

        let slots = self.views.view(view_idx).slots.clone();
        let screen_focused = ui.ctx().input(|i| i.focused);
        let selected_id = self.sidebar_ptz_cam.clone();
        if !is_aux {
            self.ensure_pad_focus();
        } else {
            self.ensure_aux_pad_focus();
        }
        let pad_focus = if is_aux {
            self.aux_pad_focus_slot
        } else {
            self.pad_focus_slot
        };
        let mut drop_action: Option<(usize, DragPayload)> = None;
        let mut fullscreen: Option<usize> = None;
        let mut clear: Option<usize> = None;
        let mut exit_os_fullscreen = false;
        let mut select: Option<String> = None;
        let mut clear_selection = false;
        let mut focus_slot: Option<usize> = None;

        for (i, slot) in slots.iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let x = full.min.x + gap + col as f32 * (cell_w + gap);
            let y = full.min.y + gap + row as f32 * (cell_h + gap);
            let cell = Rect::from_min_size(egui::pos2(x, y), Vec2::new(cell_w, cell_h));
            let id = Id::new(("grid_slot", view_idx, i));

            let sense = Sense::click_and_drag();
            let response = ui.interact(cell, id, sense);

            if response.drag_started() {
                if slot.is_some() {
                    self.cross_drag = Some(DragPayload::FromSlot {
                        view: view_idx,
                        slot: i,
                    });
                }
            }

            if let Some(cam_id) = slot {
                let selected = self.show_ptz_selection_here(is_aux, screen_focused)
                    && selected_id.as_deref() == Some(cam_id.as_str());
                let has_ptz = self.camera_by_id(cam_id).is_some_and(|c| c.ptz.is_some());
                if let Some(cam) = self.camera_by_id(cam_id) {
                    self.paint_cell_contents(ui, cam, cell, response.hovered(), selected);
                } else {
                    ui.painter()
                        .rect_filled(cell, 0.0, Color32::from_rgb(12, 14, 18));
                    ui.painter().text(
                        cell.center(),
                        egui::Align2::CENTER_CENTER,
                        "Missing camera",
                        self.scaled_font(13.0),
                        Color32::from_rgb(180, 100, 100),
                    );
                }
                if selected {
                    ui.painter().rect_stroke(
                        cell.shrink(1.0),
                        0.0,
                        egui::Stroke::new(self.outline_width, selection_border(has_ptz)),
                        egui::StrokeKind::Inside,
                    );
                }
                if screen_focused && pad_focus == Some(i) && !selected {
                    ui.painter().rect_stroke(
                        cell.shrink(1.0),
                        0.0,
                        egui::Stroke::new(self.outline_width.max(2.0_f32), self.accent),
                        egui::StrokeKind::Inside,
                    );
                }
                response.dnd_set_drag_payload(DragPayload::FromSlot {
                    view: view_idx,
                    slot: i,
                });
            } else {
                ui.painter()
                    .rect_filled(cell, 0.0, Color32::from_rgb(12, 14, 18));
                ui.painter().text(
                    cell.center(),
                    egui::Align2::CENTER_CENTER,
                    "Drop camera here",
                    self.scaled_font(13.0),
                    theme::MUTED,
                );
                if screen_focused && pad_focus == Some(i) {
                    ui.painter().rect_stroke(
                        cell.shrink(1.0),
                        0.0,
                        egui::Stroke::new(self.outline_width.max(2.0_f32), self.accent),
                        egui::StrokeKind::Inside,
                    );
                }
            }

            let hovering_drop = response.dnd_hover_payload::<DragPayload>().is_some()
                || (response.contains_pointer() && self.cross_drag.is_some());
            if hovering_drop {
                ui.painter().rect_stroke(
                    cell.shrink(1.0),
                    0.0,
                    egui::Stroke::new(self.outline_width.max(2.0_f32), self.accent),
                    egui::StrokeKind::Inside,
                );
            }

            if let Some(payload) = response.dnd_release_payload::<DragPayload>() {
                drop_action = Some((i, (*payload).clone()));
                self.cross_drag = None;
            } else if response.contains_pointer() && ui.input(|inp| inp.pointer.primary_released())
            {
                if let Some(payload) = self.cross_drag.take() {
                    drop_action = Some((i, payload));
                }
            }
            if response.clicked() {
                // Single-click selects the slot (destination for library double-click).
                focus_slot = Some(i);
                if let Some(cam_id) = slot {
                    select = Some(cam_id.clone());
                } else {
                    clear_selection = true;
                }
            }
            if response.double_clicked() && slot.is_some() {
                fullscreen = Some(i);
            }
            if response.secondary_clicked() {
                let os_fs = if is_aux {
                    self.aux_window_fullscreen
                } else {
                    self.window_fullscreen
                };
                if os_fs {
                    exit_os_fullscreen = true;
                } else if slot.is_some() {
                    clear = Some(i);
                }
            }
        }

        if let Some((idx, payload)) = drop_action {
            self.apply_drop(view_idx, idx, payload);
        }
        if clear_selection {
            self.clear_camera_selection();
        }
        if let Some(id) = select {
            self.select_camera(&id);
        }
        if let Some(idx) = focus_slot {
            if is_aux {
                self.aux_pad_focus_slot = Some(idx);
            } else {
                self.pad_focus_slot = Some(idx);
            }
        }
        if let Some(idx) = fullscreen {
            self.enter_fullscreen_at(view_idx, idx, is_aux);
        }
        if exit_os_fullscreen {
            if is_aux {
                self.aux_window_fullscreen = false;
            } else {
                self.set_window_fullscreen(ui.ctx(), false);
            }
        }
        if let Some(idx) = clear {
            self.pending_clear_slot = Some((view_idx, idx));
        }
    }

    pub(super) fn draw_clear_slot_dialog(&mut self, ctx: &egui::Context) {
        let Some((view_idx, idx)) = self.pending_clear_slot else {
            return;
        };
        let name = self
            .views
            .view(view_idx)
            .slots
            .get(idx)
            .and_then(|s| s.as_deref())
            .and_then(|id| self.camera_by_id(id).map(|c| c.name.clone()))
            .unwrap_or_else(|| "this camera".into());

        let mut confirmed = false;
        let mut cancelled = false;
        let mut open = true;
        egui::Window::new("Remove camera")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .order(egui::Order::Foreground)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(format!("Remove {name} from this view?"));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Remove").clicked() {
                        confirmed = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancelled = true;
                    }
                });
            });

        if confirmed {
            self.pending_clear_slot = None;
            self.clear_slot(view_idx, idx);
        } else if cancelled || !open {
            self.pending_clear_slot = None;
        }
    }

    pub(super) fn draw_gate_confirm_dialog(&mut self, ctx: &egui::Context) {
        if !self.pending_gate_confirm {
            return;
        }

        let mut confirmed = false;
        let mut cancelled = false;
        let mut open = true;
        if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            confirmed = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            cancelled = true;
        }

        egui::Window::new("Open Gate?")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .order(egui::Order::Foreground)
            .default_width(420.0)
            .min_width(380.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(12.0);
                    ui.label(
                        egui::RichText::new(icons::QUESTION)
                            .size(72.0)
                            .color(self.accent),
                    );
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new("Open the gate?").size(28.0).strong());
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Enter or ✕ to open  ·  Esc / Cancel to abort")
                            .size(14.0)
                            .weak(),
                    );
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        let btn_h = 40.0;
                        let btn_w = 140.0;
                        let gap = 12.0;
                        let total = btn_w * 2.0 + gap;
                        let inset = ((ui.available_width() - total) * 0.5).max(0.0);
                        if inset > 0.0 && inset.is_finite() {
                            ui.add_space(inset);
                        }
                        if ui
                            .add_sized(
                                [btn_w, btn_h],
                                egui::Button::new(
                                    egui::RichText::new("Open Gate").size(18.0).strong(),
                                ),
                            )
                            .clicked()
                        {
                            confirmed = true;
                        }
                        ui.add_space(gap);
                        if ui
                            .add_sized(
                                [btn_w, btn_h],
                                egui::Button::new(egui::RichText::new("Cancel").size(18.0)),
                            )
                            .clicked()
                        {
                            cancelled = true;
                        }
                    });
                    ui.add_space(12.0);
                });
            });

        if confirmed {
            self.pending_gate_confirm = false;
            self.open_gates();
        } else if cancelled || !open {
            self.pending_gate_confirm = false;
        }
    }

    pub(super) fn draw_anpr_alert(&mut self, ctx: &egui::Context) {
        let Some(alert) = &self.anpr_alert else {
            return;
        };

        let title = format!("ANPR: {}", alert.person);
        let plate = alert.plate.clone();
        let person = alert.person.clone();
        let elapsed = alert.at.elapsed().as_secs();
        let texture = alert.texture.clone();
        let mut silent = self.anpr.silent();
        let mut dismiss = false;
        let mut open = true;

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            dismiss = true;
        }

        egui::Window::new(title)
            .collapsible(false)
            .resizable(true)
            .default_width(520.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .order(egui::Order::Foreground)
            .open(&mut open)
            .show(ctx, |ui| {
                if let Some(tex) = &texture {
                    let max_w = ui.available_width().min(640.0);
                    let size = tex.size_vec2();
                    let scale = (max_w / size.x).min(360.0 / size.y).min(1.0);
                    ui.image((tex.id(), size * scale));
                }
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(format!("{person}  ·  {plate}"))
                        .size(18.0)
                        .strong(),
                );
                ui.label(
                    egui::RichText::new(format!("{elapsed}s ago"))
                        .small()
                        .weak(),
                );
                ui.add_space(6.0);
                if ui.checkbox(&mut silent, "Mute alert audio").changed() {
                    self.anpr.set_silent(silent);
                    self.anpr_draft.silent = silent;
                    self.schedule_anpr_persist();
                }
                ui.add_space(4.0);
                if ui.button("Dismiss").clicked() {
                    dismiss = true;
                }
            });

        if dismiss || !open {
            self.anpr_alert = None;
        }
    }
}

fn selection_border(has_ptz: bool) -> Color32 {
    if has_ptz {
        Color32::from_rgb(70, 200, 110)
    } else {
        Color32::from_rgb(220, 70, 70)
    }
}

#[allow(dead_code)] // Used only by hidden park action UI.
fn park_action_hint(park: &ParkAction) -> String {
    let action = match (park.action_type.as_deref(), park.action_num) {
        (Some(kind), Some(n)) if n > 0 => format!("{kind} {n}"),
        (Some(kind), _) => kind.to_string(),
        _ => "idle return".into(),
    };
    match park.park_time_sec {
        Some(sec) => format!("{action} · {sec}s"),
        None => action,
    }
}

fn fitted_rect(cell: Rect, video_aspect: f32, fit: FitMode) -> Rect {
    let cell_aspect = cell.width() / cell.height().max(1.0);
    match fit {
        FitMode::Fill => cell,
        FitMode::Contain => {
            if video_aspect > cell_aspect {
                let h = cell.width() / video_aspect;
                Rect::from_center_size(cell.center(), Vec2::new(cell.width(), h))
            } else {
                let w = cell.height() * video_aspect;
                Rect::from_center_size(cell.center(), Vec2::new(w, cell.height()))
            }
        }
        FitMode::Cover => {
            if video_aspect > cell_aspect {
                let w = cell.height() * video_aspect;
                Rect::from_center_size(cell.center(), Vec2::new(w, cell.height()))
            } else {
                let h = cell.width() / video_aspect;
                Rect::from_center_size(cell.center(), Vec2::new(cell.width(), h))
            }
        }
    }
}

struct PatrolChoice {
    id: u32,
    name: String,
    preset_id: Option<u32>,
}

/// `None` while presets or patrols are still loading.
fn patrol_choices(
    presets: &PresetListStatus,
    patrols: &PatrolListStatus,
) -> Option<Vec<PatrolChoice>> {
    let preset_list = match presets {
        PresetListStatus::Ready(list) => list.as_slice(),
        PresetListStatus::Error(_) => &[],
        PresetListStatus::Idle | PresetListStatus::Loading => return None,
    };
    let patrol_list = match patrols {
        PatrolListStatus::Ready(list) => list.as_slice(),
        PatrolListStatus::Error(_) => &[],
        PatrolListStatus::Idle | PatrolListStatus::Loading => return None,
    };

    let mut call_presets = std::collections::BTreeMap::<u32, u32>::new();
    for preset in preset_list {
        if let Some(id) = call_patrol_number(&preset.name) {
            call_presets.insert(id, preset.id);
        }
    }

    let mut choices = Vec::new();
    if !patrol_list.is_empty() {
        // Camera patrol slots are the source of truth. Call-patrol presets only
        // start a slot the camera actually lists.
        for patrol in patrol_list {
            let preset_id = call_presets.get(&patrol.id).copied();
            if patrol.configured || preset_id.is_some() {
                choices.push(PatrolChoice {
                    id: patrol.id,
                    name: patrol.name.clone(),
                    preset_id,
                });
            }
        }
    } else {
        for (id, preset_id) in call_presets {
            choices.push(PatrolChoice {
                id,
                name: format!("Patrol {id}"),
                preset_id: Some(preset_id),
            });
        }
    }
    Some(choices)
}

fn sidebar_list_row(ui: &mut egui::Ui, label: &str, accent: Color32) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 6.0, theme::ROW_HOVER);
    }
    ui.painter().text(
        rect.left_center() + Vec2::new(6.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        if response.hovered() {
            accent
        } else {
            Color32::from_rgb(220, 220, 220)
        },
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

const PERF_OK: Color32 = Color32::from_rgb(90, 200, 140);
const PERF_WARN: Color32 = Color32::from_rgb(255, 186, 92);
const PERF_BAD: Color32 = Color32::from_rgb(255, 120, 110);
const PERF_H264: Color32 = Color32::from_rgb(120, 190, 255);
const PERF_H265: Color32 = Color32::from_rgb(255, 170, 90);

fn perf_chip(ui: &mut egui::Ui, label: &str, value: &str, color: Color32) -> egui::Response {
    egui::Frame::new()
        .fill(theme::ELEVATED)
        .stroke(egui::Stroke::new(1.0_f32, color.linear_multiply(0.55)))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(label).small().color(theme::MUTED));
                ui.label(egui::RichText::new(value).strong().color(color));
            });
        })
        .response
}

fn fmt_temp(temp: Option<f32>) -> String {
    temp.map(|t| format!("{t:.0} °C"))
        .unwrap_or_else(|| "—".into())
}

fn fmt_opt_pct(pct: Option<f32>) -> String {
    pct.map(|p| format!("{p:.0}%"))
        .unwrap_or_else(|| "—".into())
}

fn fmt_gib_pair(used: f64, total: f64) -> String {
    if total <= 0.0 {
        "—".into()
    } else {
        format!("{used:.1}/{total:.1} GiB")
    }
}

fn fmt_opt_gib_pair(used: Option<f64>, total: Option<f64>) -> String {
    match (used, total) {
        (Some(used), Some(total)) => fmt_gib_pair(used, total),
        _ => "—".into(),
    }
}

fn mem_pct(used: f64, total: f64) -> f32 {
    if total <= 0.0 {
        0.0
    } else {
        ((used / total) * 100.0) as f32
    }
}

fn temp_color(temp: Option<f32>) -> Color32 {
    match temp {
        Some(t) if t >= 90.0 => PERF_BAD,
        Some(t) if t >= 80.0 => PERF_WARN,
        Some(_) => PERF_OK,
        None => theme::MUTED,
    }
}

fn fps_color(fps: f32, target: f32) -> Color32 {
    if fps >= target * 0.85 {
        PERF_OK
    } else if fps >= target * 0.55 {
        PERF_WARN
    } else {
        PERF_BAD
    }
}

fn fps_vs_target(fps: f32, max_fps: i32, running: bool) -> Color32 {
    if !running {
        return PERF_BAD;
    }
    let target = max_fps.max(1) as f32;
    fps_color(fps, target)
}

fn gap_color(gap_ms: u64) -> Color32 {
    if gap_ms == 0 || gap_ms <= 220 {
        PERF_OK
    } else if gap_ms <= 400 {
        PERF_WARN
    } else {
        PERF_BAD
    }
}

fn load_color(pct: f32) -> Color32 {
    if pct < 70.0 {
        PERF_OK
    } else if pct < 90.0 {
        PERF_WARN
    } else {
        PERF_BAD
    }
}

fn rate_warn(value: f32, watch: f32, bad: f32) -> Color32 {
    if value >= bad {
        PERF_BAD
    } else if value >= watch {
        PERF_WARN
    } else {
        PERF_OK
    }
}

fn copy_color(us: f32) -> Color32 {
    if us < 1500.0 {
        PERF_OK
    } else if us < 4000.0 {
        PERF_WARN
    } else {
        PERF_BAD
    }
}

fn codec_color(codec: &str) -> Color32 {
    match codec {
        "H264" => PERF_H264,
        "H265" => PERF_H265,
        _ => theme::MUTED,
    }
}

fn format_download_bytes(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KiB", n as f64 / 1024.0)
    } else {
        format!("{:.1} MiB", n as f64 / (1024.0 * 1024.0))
    }
}
