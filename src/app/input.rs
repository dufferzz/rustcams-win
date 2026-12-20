use super::ViewerApp;
use crate::ptz::{PtzVector, PTZ_MOVE_SPEED, PTZ_ZOOM_SPEED};
use eframe::egui;
use gilrs::{Axis, Button};

pub(super) struct ControllerReadout {
    pub name: String,
    pub lx: f32,
    pub ly: f32,
    pub lb: f32,
    pub rb: f32,
    pub lt: f32,
    pub rt: f32,
}

impl ViewerApp {
    pub(super) fn handle_keys(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.pending_gate_confirm {
                self.pending_gate_confirm = false;
            } else if self.show_settings {
                self.show_settings = false;
            } else if self.pending_clear_slot.is_some() {
                self.pending_clear_slot = None;
            } else if self.fullscreen_slot.is_some() {
                self.exit_fullscreen();
            } else if self.aux_fullscreen_slot.is_some() {
                self.exit_aux_fullscreen();
            } else if self.window_fullscreen {
                self.set_window_fullscreen(ctx, false);
            }
        }
        if self.pending_gate_confirm && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.pending_gate_confirm = false;
            self.open_gates();
            return;
        }
        if ctx.input(|i| i.focused) {
            self.handle_window_hotkeys(ctx, false);
        }
    }

    /// F11 toggles OS fullscreen. Enter shows the selected camera as 1×1.
    pub(super) fn handle_window_hotkeys(&mut self, ctx: &egui::Context, aux: bool) {
        if self.keyboard_grid_nav_blocked(ctx) || ctx.wants_keyboard_input() {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F11)) {
            if aux {
                self.aux_window_fullscreen = !self.aux_window_fullscreen;
            } else {
                let on = !self.window_fullscreen;
                self.set_window_fullscreen(ctx, on);
            }
        }
        let cam_fs = if aux {
            self.aux_fullscreen_slot.is_some()
        } else {
            self.fullscreen_slot.is_some()
        };
        if !cam_fs && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.promote_focused_camera_to_single(aux);
        }
    }
    /// Poll keyboard + DualShock axes into a continuous PTZ command.
    pub(super) fn handle_ptz_input(&mut self, ctx: &egui::Context) {
        let (mut pan, mut tilt, mut zoom, mut focus) = (0i32, 0i32, 0i32, 0i32);

        // Arrow keys pan/tilt only while a camera is fullscreen on this window.
        // On the grid they move selection (same as the D-pad).
        let main_arrows_ptz =
            self.main_focused && self.fullscreen_slot.is_some() && !ctx.wants_keyboard_input();
        ctx.input(|i| {
            if main_arrows_ptz {
                if i.key_down(egui::Key::ArrowLeft) {
                    pan -= PTZ_MOVE_SPEED;
                }
                if i.key_down(egui::Key::ArrowRight) {
                    pan += PTZ_MOVE_SPEED;
                }
                if i.key_down(egui::Key::ArrowUp) {
                    tilt += PTZ_MOVE_SPEED;
                }
                if i.key_down(egui::Key::ArrowDown) {
                    tilt -= PTZ_MOVE_SPEED;
                }
            }
            // Zoom: =/+ / PageUp in; - / PageDown out.
            if i.key_down(egui::Key::Equals)
                || i.key_down(egui::Key::Plus)
                || i.key_down(egui::Key::PageUp)
            {
                zoom += PTZ_ZOOM_SPEED;
            }
            if i.key_down(egui::Key::Minus) || i.key_down(egui::Key::PageDown) {
                zoom -= PTZ_ZOOM_SPEED;
            }
            // Focus: , near; . far (same idea as L1 / R1).
            if i.key_down(egui::Key::Comma) {
                focus -= PTZ_ZOOM_SPEED;
            }
            if i.key_down(egui::Key::Period) {
                focus += PTZ_ZOOM_SPEED;
            }
        });

        let mut cross = false;
        let mut triangle = false;
        let mut square = false;
        let mut l1 = false;
        let mut extra_cancel = false;
        let mut dpad = (0i8, 0i8);

        let on_aux = self.gamepad_targets_aux();
        let cam_fs = if on_aux {
            self.aux_fullscreen_slot.is_some()
        } else {
            self.fullscreen_slot.is_some()
        };

        if let Some(gilrs) = self.gilrs.as_mut() {
            while gilrs.next_event().is_some() {}
            if let Some((_id, gamepad)) = gilrs.gamepads().next() {
                let stick_dz = self.stick_deadzone;
                let shoulder_dz = self.shoulder_deadzone;
                let lx = axis_with_deadzone(gamepad.value(Axis::LeftStickX), stick_dz);
                let ly = axis_with_deadzone(gamepad.value(Axis::LeftStickY), stick_dz);
                // Stick up (gilrs Y negative) → tilt+; keyboard already uses +tilt for Up.
                pan = merge_axis(pan, stick_to_speed(lx, PTZ_MOVE_SPEED));
                tilt = merge_axis(tilt, stick_to_speed(ly, PTZ_MOVE_SPEED));

                dpad = dpad_dir(&gamepad);
                // D-pad PTZ only in camera fullscreen; on the grid it moves focus.
                if cam_fs {
                    if dpad.0 < 0 {
                        pan = merge_axis(pan, -PTZ_MOVE_SPEED);
                    } else if dpad.0 > 0 {
                        pan = merge_axis(pan, PTZ_MOVE_SPEED);
                    }
                    if dpad.1 < 0 {
                        tilt = merge_axis(tilt, PTZ_MOVE_SPEED);
                    } else if dpad.1 > 0 {
                        tilt = merge_axis(tilt, -PTZ_MOVE_SPEED);
                    }
                }

                let l2 =
                    trigger_with_deadzone(raw_trigger(&gamepad, Button::LeftTrigger2), shoulder_dz);
                let r2 = trigger_with_deadzone(
                    raw_trigger(&gamepad, Button::RightTrigger2),
                    shoulder_dz,
                );
                if l2 > 0.0 || r2 > 0.0 {
                    zoom = merge_axis(zoom, stick_to_speed(r2 - l2, PTZ_ZOOM_SPEED));
                }

                let lb =
                    trigger_with_deadzone(raw_trigger(&gamepad, Button::LeftTrigger), shoulder_dz);
                let rb =
                    trigger_with_deadzone(raw_trigger(&gamepad, Button::RightTrigger), shoulder_dz);
                if lb > 0.0 {
                    focus = -PTZ_ZOOM_SPEED;
                } else if rb > 0.0 {
                    focus = PTZ_ZOOM_SPEED;
                }

                l1 = gamepad.is_pressed(Button::Select);
                cross = gamepad.is_pressed(Button::South);
                triangle = gamepad.is_pressed(Button::North);
                square = gamepad.is_pressed(Button::West);
                extra_cancel = gamepad.is_pressed(Button::East)
                    || gamepad.is_pressed(Button::Start)
                    || rb > 0.0
                    || l2 > 0.0
                    || r2 > 0.0
                    || gamepad.is_pressed(Button::LeftThumb);
            }
        }

        if self.pending_gate_confirm {
            let other_edge = (triangle && !self.last_triangle)
                || (square && !self.last_square)
                || (extra_cancel && !self.last_gate_cancel)
                || (l1 && !self.last_l1)
                || (dpad != (0, 0) && dpad != self.last_dpad);
            if cross && !self.last_cross {
                self.pending_gate_confirm = false;
                self.open_gates();
            } else if other_edge {
                self.pending_gate_confirm = false;
            }
            self.last_cross = cross;
            self.last_triangle = triangle;
            self.last_square = square;
            self.last_l1 = l1;
            self.last_dpad = dpad;
            self.last_gate_cancel = extra_cancel;
            if !self.last_ptz.is_stop() {
                self.ptz_stop();
            }
            self.ptz_hold_keys = false;
            return;
        }

        let on_grid = !cam_fs;
        if on_grid && dpad != (0, 0) && dpad != self.last_dpad {
            self.move_pad_focus(dpad.0 as i32, dpad.1 as i32, on_aux);
        }
        self.last_dpad = dpad;
        if on_grid && self.main_focused && !on_aux {
            self.handle_keyboard_grid_nav(ctx, false);
        }

        if triangle && !self.last_triangle {
            if on_aux {
                if self.aux_fullscreen_slot.is_some() {
                    self.exit_aux_fullscreen();
                } else {
                    self.aux_window_fullscreen = !self.aux_window_fullscreen;
                }
            } else if self.fullscreen_slot.is_some() {
                self.exit_fullscreen();
            } else {
                let on = !self.window_fullscreen;
                self.set_window_fullscreen(ctx, on);
            }
        }
        self.last_triangle = triangle;

        if on_grid && cross && !self.last_cross {
            self.select_focused_slot(on_aux);
        }
        self.last_cross = cross;

        if l1 && !self.last_l1 && !self.show_settings {
            self.prompt_open_gates();
        }
        self.last_l1 = l1;
        self.last_gate_cancel = extra_cancel;

        let rearm = self.ptz_rearm_buttons;
        self.ptz_rearm_buttons = false;

        let Some(target) = self.active_ptz_target() else {
            self.last_square = square;
            if !self.last_ptz.is_stop() {
                self.ptz_stop();
            }
            self.ptz_hold_keys = false;
            return;
        };

        if rearm {
            self.last_square = square;
        } else if square && !self.last_square {
            self.ptz_stop();
            self.ptz.start_patrol(target.clone(), 1);
        }
        self.last_square = square;

        let vec = PtzVector {
            pan,
            tilt,
            zoom,
            focus,
        };
        if !vec.is_stop() {
            self.apply_ptz_vector(vec);
            self.ptz_hold_keys = true;
        } else if self.ptz_hold_keys {
            self.apply_ptz_vector(PtzVector::STOP);
            self.ptz_hold_keys = false;
        }
    }

    pub(super) fn ensure_pad_focus(&mut self) {
        self.ensure_pad_focus_for(self.views.active, false);
    }

    pub(super) fn ensure_aux_pad_focus(&mut self) {
        self.ensure_pad_focus_for(self.aux_view, true);
    }

    fn ensure_pad_focus_for(&mut self, view_idx: usize, aux: bool) {
        let n = self.views.view(view_idx).slots.len();
        let slot = if aux {
            &mut self.aux_pad_focus_slot
        } else {
            &mut self.pad_focus_slot
        };
        if n == 0 {
            *slot = None;
            return;
        }
        if let Some(i) = *slot {
            if i < n {
                return;
            }
        }
        let selected = self.sidebar_ptz_cam.as_deref();
        let idx = self
            .views
            .view(view_idx)
            .slots
            .iter()
            .position(|s| s.as_deref() == selected)
            .unwrap_or(0);
        *slot = Some(idx.min(n - 1));
    }

    pub(super) fn handle_keyboard_grid_nav(&mut self, ctx: &egui::Context, aux: bool) {
        if self.keyboard_grid_nav_blocked(ctx) {
            return;
        }
        let cam_fs = if aux {
            self.aux_fullscreen_slot.is_some()
        } else {
            self.fullscreen_slot.is_some()
        };
        if cam_fs {
            return;
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        let (dx, dy) = ctx.input(|i| {
            let mut dx = 0i32;
            let mut dy = 0i32;
            if i.key_pressed(egui::Key::ArrowLeft) {
                dx -= 1;
            }
            if i.key_pressed(egui::Key::ArrowRight) {
                dx += 1;
            }
            if i.key_pressed(egui::Key::ArrowUp) {
                dy -= 1;
            }
            if i.key_pressed(egui::Key::ArrowDown) {
                dy += 1;
            }
            (dx, dy)
        });
        if dx != 0 || dy != 0 {
            self.move_pad_focus(dx, dy, aux);
        }
    }

    fn keyboard_grid_nav_blocked(&self, ctx: &egui::Context) -> bool {
        self.show_settings
            || self.show_rename
            || self.library_renaming.is_some()
            || self.pending_gate_confirm
            || self.pending_clear_slot.is_some()
            || ctx.memory(|m| m.any_popup_open())
    }

    fn move_pad_focus(&mut self, dx: i32, dy: i32, aux: bool) {
        if aux {
            self.ensure_aux_pad_focus();
        } else {
            self.ensure_pad_focus();
        }
        let view_idx = if aux {
            self.aux_view
        } else {
            self.views.active
        };
        let layout = self.views.view(view_idx).layout;
        let cols = layout.cols() as i32;
        let rows = layout.rows() as i32;
        if cols == 0 || rows == 0 {
            return;
        }
        let idx = if aux {
            self.aux_pad_focus_slot
        } else {
            self.pad_focus_slot
        };
        let Some(idx) = idx else {
            return;
        };
        let col = (idx as i32 % cols + dx).rem_euclid(cols);
        let next_row = idx as i32 / cols + dy;
        if dy != 0 && (next_row < 0 || next_row >= rows) {
            let dir = if next_row >= rows { 1 } else { -1 };
            if self.step_to_adjacent_view(aux, dir, col) {
                return;
            }
        }
        let row = next_row.rem_euclid(rows);
        let next = (row * cols + col) as usize;
        if aux {
            self.aux_pad_focus_slot = Some(next);
        } else {
            self.pad_focus_slot = Some(next);
        }
        if let Some(id) = self.views.view(view_idx).slots.get(next).cloned().flatten() {
            self.select_camera(&id);
        }
    }

    /// Next view in `dir` (+1 down / -1 up) that actually has a camera slotted.
    fn adjacent_filled_view(&self, from: usize, dir: i32) -> Option<usize> {
        let n = self.views.views.len() as i32;
        if n == 0 || dir == 0 {
            return None;
        }
        let mut i = from as i32;
        loop {
            i += dir;
            if i < 0 || i >= n {
                return None;
            }
            let idx = i as usize;
            if self.views.views[idx]
                .slots
                .iter()
                .any(|slot| slot.is_some())
            {
                return Some(idx);
            }
        }
    }

    /// Walk off the top or bottom of the grid into the neighboring camera view.
    /// Lands on the same column of the first row (down) or last row (up).
    fn step_to_adjacent_view(&mut self, aux: bool, dir: i32, col: i32) -> bool {
        let current = if aux {
            self.aux_view
        } else {
            self.views.active
        };
        let Some(next_idx) = self.adjacent_filled_view(current, dir) else {
            return false;
        };
        if aux {
            self.aux_view = next_idx;
            self.aux_fullscreen_slot = None;
        } else {
            self.views.active = next_idx;
            self.exit_fullscreen();
        }
        let layout = self.views.view(next_idx).layout;
        let cols = (layout.cols().max(1)) as i32;
        let rows = (layout.rows().max(1)) as i32;
        let col = col.rem_euclid(cols);
        let row = if dir > 0 { 0 } else { rows - 1 };
        let n = self.views.view(next_idx).slots.len();
        self.save_ui_prefs();
        if n == 0 {
            return true;
        }
        let slot = ((row * cols + col) as usize).min(n - 1);
        if aux {
            self.aux_pad_focus_slot = Some(slot);
        } else {
            self.pad_focus_slot = Some(slot);
        }
        if let Some(id) = self
            .views
            .view(next_idx)
            .slots
            .get(slot)
            .cloned()
            .flatten()
        {
            self.select_camera(&id);
        }
        true
    }

    pub(super) fn controller_readout(&self) -> Option<ControllerReadout> {
        let gilrs = self.gilrs.as_ref()?;
        let (_id, gamepad) = gilrs.gamepads().next()?;
        Some(ControllerReadout {
            name: gamepad.name().to_string(),
            lx: gamepad.value(Axis::LeftStickX),
            ly: gamepad.value(Axis::LeftStickY),
            lb: raw_trigger(&gamepad, Button::LeftTrigger),
            rb: raw_trigger(&gamepad, Button::RightTrigger),
            lt: raw_trigger(&gamepad, Button::LeftTrigger2),
            rt: raw_trigger(&gamepad, Button::RightTrigger2),
        })
    }

    fn select_focused_slot(&mut self, aux: bool) {
        if aux {
            self.ensure_aux_pad_focus();
        } else {
            self.ensure_pad_focus();
        }
        let view_idx = if aux {
            self.aux_view
        } else {
            self.views.active
        };
        let idx = if aux {
            self.aux_pad_focus_slot
        } else {
            self.pad_focus_slot
        };
        let Some(idx) = idx else {
            return;
        };
        if let Some(id) = self.views.view(view_idx).slots.get(idx).cloned().flatten() {
            self.select_camera(&id);
            self.enter_fullscreen_at(view_idx, idx, aux);
        }
    }

    /// Show the focused grid camera as a single pane, without camera or OS fullscreen.
    fn promote_focused_camera_to_single(&mut self, aux: bool) {
        if aux {
            self.ensure_aux_pad_focus();
        } else {
            self.ensure_pad_focus();
        }
        let view_idx = if aux {
            self.aux_view
        } else {
            self.views.active
        };
        let idx = if aux {
            self.aux_pad_focus_slot
        } else {
            self.pad_focus_slot
        };
        let Some(idx) = idx else {
            return;
        };
        let Some(cam_id) = self.views.view(view_idx).slots.get(idx).cloned().flatten() else {
            return;
        };
        if idx != 0 {
            self.views.view_mut(view_idx).slots.swap(0, idx);
            self.views.mark_dirty();
        }
        if self.views.view(view_idx).layout != crate::layout::Layout::One {
            self.set_layout_at(view_idx, crate::layout::Layout::One);
        }
        if aux {
            self.aux_pad_focus_slot = Some(0);
        } else {
            self.pad_focus_slot = Some(0);
        }
        self.select_camera(&cam_id);
    }
}

fn dpad_dir(gamepad: &gilrs::Gamepad<'_>) -> (i8, i8) {
    let mut dx: i8 = 0;
    let mut dy: i8 = 0;
    if gamepad.is_pressed(Button::DPadLeft) {
        dx -= 1;
    }
    if gamepad.is_pressed(Button::DPadRight) {
        dx += 1;
    }
    if gamepad.is_pressed(Button::DPadUp) {
        dy -= 1;
    }
    if gamepad.is_pressed(Button::DPadDown) {
        dy += 1;
    }
    let ax = gamepad.value(Axis::DPadX);
    let ay = gamepad.value(Axis::DPadY);
    if ax <= -0.5 {
        dx = -1;
    } else if ax >= 0.5 {
        dx = 1;
    }
    if ay <= -0.5 {
        dy = -1;
    } else if ay >= 0.5 {
        dy = 1;
    }
    (dx, dy)
}

fn stick_to_speed(v: f32, base: i32) -> i32 {
    if v.abs() < 0.01 {
        return 0;
    }
    // Four stepped buckets: base, +10, +20, +30 (clamped to 100).
    let mag = v.abs().clamp(0.0, 1.0);
    let step = if mag < 0.35 {
        0
    } else if mag < 0.6 {
        1
    } else if mag < 0.85 {
        2
    } else {
        3
    };
    let speed = (base + step * 10).clamp(1, 100);
    if v < 0.0 {
        -speed
    } else {
        speed
    }
}

fn axis_with_deadzone(v: f32, deadzone: f32) -> f32 {
    if v.abs() < deadzone {
        0.0
    } else {
        let sign = v.signum();
        let mag = ((v.abs() - deadzone) / (1.0 - deadzone)).clamp(0.0, 1.0);
        sign * mag
    }
}

fn merge_axis(a: i32, b: i32) -> i32 {
    // Prefer the larger magnitude when both sources contribute.
    if a.abs() >= b.abs() {
        a
    } else {
        b
    }
}

fn raw_trigger(gamepad: &gilrs::Gamepad<'_>, button: Button) -> f32 {
    gamepad
        .button_data(button)
        .map(|d| d.value())
        .unwrap_or(0.0)
        .clamp(0.0, 1.0)
}

fn trigger_with_deadzone(v: f32, deadzone: f32) -> f32 {
    let deadzone = deadzone.clamp(0.0, 0.9);
    if v <= deadzone {
        0.0
    } else {
        ((v - deadzone) / (1.0 - deadzone)).clamp(0.0, 1.0)
    }
}
