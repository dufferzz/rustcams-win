//! Shared chrome: palette, type, rounding, and a few compact controls.

use super::settings::{clamp_ui_scale, CANVAS_BG, PANEL_BG};
use eframe::egui;
use egui::{Color32, CornerRadius, Id, Margin, Rect, Sense, Shadow, Stroke, Ui, Vec2};

pub const HAIRLINE: Color32 = Color32::from_rgb(38, 42, 50);
pub const ELEVATED: Color32 = Color32::from_rgb(26, 29, 36);
pub const MUTED: Color32 = Color32::from_rgb(138, 146, 158);
pub const TEXT: Color32 = Color32::from_rgb(226, 230, 236);
pub const ROW_HOVER: Color32 = Color32::from_rgb(30, 34, 42);
pub const CHIP_IDLE: Color32 = Color32::from_rgb(28, 32, 40);

const BASE_FONT_SIZE: f32 = 14.0;
const BASE_ICON_SIZE: f32 = 16.0;
const WIDGET_RADIUS: u8 = 7;

pub fn apply(ctx: &egui::Context, accent: Color32, ui_scale: f32, animations: bool) {
    let [r, g, b, _] = accent.to_array();
    let fill = Color32::from_rgba_unmultiplied(r, g, b, 56);
    let mut v = egui::Visuals::dark();
    v.dark_mode = true;
    v.override_text_color = Some(TEXT);
    v.panel_fill = PANEL_BG;
    v.window_fill = Color32::from_rgb(20, 23, 28);
    v.extreme_bg_color = Color32::from_rgb(12, 14, 18);
    v.faint_bg_color = ELEVATED;
    v.code_bg_color = Color32::from_rgb(18, 20, 26);
    v.warn_fg_color = Color32::from_rgb(255, 186, 92);
    v.error_fg_color = Color32::from_rgb(255, 120, 110);

    let radius = CornerRadius::same(WIDGET_RADIUS);
    v.widgets.noninteractive.bg_fill = Color32::from_rgb(20, 23, 28);
    v.widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.noninteractive.bg_stroke = Stroke::NONE;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, MUTED);
    v.widgets.noninteractive.corner_radius = radius;

    v.widgets.inactive.bg_fill = Color32::from_rgb(32, 36, 44);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(28, 32, 40);
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.corner_radius = radius;

    v.widgets.hovered.bg_fill = Color32::from_rgb(42, 48, 58);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(38, 43, 52);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, accent.linear_multiply(0.55));
    v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    v.widgets.hovered.corner_radius = radius;
    v.widgets.hovered.expansion = 0.0;

    v.widgets.active.bg_fill = Color32::from_rgb(48, 54, 66);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(44, 50, 60);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, accent);
    v.widgets.active.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    v.widgets.active.corner_radius = radius;

    v.widgets.open.bg_fill = Color32::from_rgb(32, 36, 44);
    v.widgets.open.weak_bg_fill = Color32::from_rgb(28, 32, 40);
    v.widgets.open.bg_stroke = Stroke::NONE;
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.open.corner_radius = radius;

    v.selection.bg_fill = fill;
    v.selection.stroke = Stroke::new(1.0_f32, accent);
    v.hyperlink_color = accent;
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.window_stroke = Stroke::new(1.0_f32, HAIRLINE);
    v.window_shadow = Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(150),
    };
    v.popup_shadow = Shadow {
        offset: [0, 8],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    v.collapsing_header_frame = false;
    v.indent_has_left_vline = false;
    v.slider_trailing_fill = true;
    ctx.set_visuals(v);
    apply_type_scale(ctx, ui_scale);
    ctx.style_mut(|style| {
        style.animation_time = if animations { 0.14 } else { 0.0 };
    });
}

pub fn apply_type_scale(ctx: &egui::Context, ui_scale: f32) {
    let scale = clamp_ui_scale(ui_scale);
    let font = BASE_FONT_SIZE * scale;
    let icon = BASE_ICON_SIZE * scale;
    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (
            egui::TextStyle::Small,
            egui::FontId::new(font * 0.86, egui::FontFamily::Proportional),
        ),
        (
            egui::TextStyle::Body,
            egui::FontId::new(font, egui::FontFamily::Proportional),
        ),
        (
            egui::TextStyle::Button,
            egui::FontId::new(icon, egui::FontFamily::Proportional),
        ),
        (
            egui::TextStyle::Heading,
            egui::FontId::new(font * 1.28, egui::FontFamily::Proportional),
        ),
        (
            egui::TextStyle::Monospace,
            egui::FontId::new(font * 0.92, egui::FontFamily::Monospace),
        ),
    ]
    .into();
    style.spacing.item_spacing = Vec2::new(8.0 * scale, 6.0 * scale);
    style.spacing.button_padding = Vec2::new(8.0 * scale, 5.0 * scale);
    style.spacing.interact_size = Vec2::new(22.0 * scale, 26.0 * scale);
    style.spacing.window_margin = Margin::same((12.0 * scale) as i8);
    style.spacing.menu_margin = Margin::same((8.0 * scale) as i8);
    style.spacing.indent = 16.0 * scale;
    style.spacing.icon_width = 16.0 * scale;
    style.spacing.combo_width = 120.0 * scale;
    ctx.set_style(style);
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        lerp(a.r(), b.r()),
        lerp(a.g(), b.g()),
        lerp(a.b(), b.b()),
        lerp(a.a(), b.a()),
    )
}

fn hover_press(ui: &Ui, id: Id, response: &egui::Response) -> (f32, f32) {
    let hover = ui
        .ctx()
        .animate_bool_responsive(id.with("hover"), response.hovered());
    let press = ui.ctx().animate_bool_responsive(
        id.with("press"),
        response.is_pointer_button_down_on(),
    );
    (hover, press)
}

pub fn panel_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(PANEL_BG)
        .inner_margin(Margin {
            left: 12,
            right: 12,
            top: 6,
            bottom: 6,
        })
}

pub fn canvas_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(CANVAS_BG)
        .inner_margin(Margin::ZERO)
}

pub fn paint_bottom_hairline(ui: &Ui) {
    let mut rect = ui.max_rect();
    // Inner content sits above the frame's bottom margin; draw on the panel edge.
    rect.max.y += 6.0;
    ui.painter()
        .hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0_f32, HAIRLINE));
}

pub fn icon_button(ui: &mut Ui, icon: &str, selected: bool, accent: Color32) -> egui::Response {
    let scale = ui.spacing().interact_size.y / 26.0;
    let size = Vec2::splat((30.0 * scale).max(26.0));
    let icon_size = 18.0 * scale;
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let (hover, press) = hover_press(ui, response.id, &response);
    let selected_t = ui
        .ctx()
        .animate_bool_responsive(response.id.with("sel"), selected);

    let idle = Color32::TRANSPARENT;
    let hover_fill = Color32::from_rgb(38, 43, 52);
    let press_fill = Color32::from_rgb(48, 54, 66);
    let selected_fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 48);
    let selected_hover = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 78);
    let mut fill = mix(idle, hover_fill, hover);
    fill = mix(fill, press_fill, press);
    fill = mix(fill, mix(selected_fill, selected_hover, hover), selected_t);

    let shrink = 1.0 - 0.06 * press;
    let paint = Rect::from_center_size(rect.center(), rect.size() * shrink);
    if fill.a() > 0 {
        ui.painter().rect_filled(paint, 8.0, fill);
    }
    let icon_color = mix(mix(TEXT, Color32::WHITE, hover * 0.35), accent, selected_t);
    ui.painter().text(
        paint.center(),
        egui::Align2::CENTER_CENTER,
        icon,
        egui::FontId::proportional(icon_size),
        icon_color,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn chip(ui: &mut Ui, selected: bool, label: &str, accent: Color32) -> egui::Response {
    let font = egui::FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), TEXT);
    let size = Vec2::new((galley.size().x + 16.0).max(28.0), 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let (hover, press) = hover_press(ui, response.id, &response);
    let selected_t = ui
        .ctx()
        .animate_bool_responsive(response.id.with("sel"), selected);

    let idle = CHIP_IDLE;
    let hover_fill = Color32::from_rgb(38, 43, 52);
    let press_fill = Color32::from_rgb(48, 54, 66);
    let selected_fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 52);
    let selected_hover = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 80);
    let mut fill = mix(idle, hover_fill, hover);
    fill = mix(fill, press_fill, press);
    fill = mix(fill, mix(selected_fill, selected_hover, hover), selected_t);

    let shrink = 1.0 - 0.05 * press;
    let paint = Rect::from_center_size(rect.center(), rect.size() * shrink);
    ui.painter().rect_filled(paint, 8.0, fill);
    let color = mix(mix(MUTED, TEXT, hover), accent, selected_t);
    ui.painter().text(
        paint.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font,
        color,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn text_button(ui: &mut Ui, label: &str, enabled: bool) -> egui::Response {
    let font = egui::FontId::proportional(14.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), TEXT);
    let size = Vec2::new(galley.size().x + 18.0, 28.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let (hover, press) = if enabled {
        hover_press(ui, response.id, &response)
    } else {
        (0.0, 0.0)
    };
    let idle = Color32::from_rgb(32, 36, 44);
    let hover_fill = Color32::from_rgb(42, 48, 58);
    let press_fill = Color32::from_rgb(48, 54, 66);
    let mut fill = mix(idle, hover_fill, hover);
    fill = mix(fill, press_fill, press);
    if !enabled {
        fill = mix(fill, Color32::from_rgb(24, 27, 33), 0.45);
    }
    let shrink = 1.0 - 0.04 * press;
    let paint = Rect::from_center_size(rect.center(), rect.size() * shrink);
    ui.painter().rect_filled(paint, 8.0, fill);
    let color = if enabled {
        mix(TEXT, Color32::WHITE, hover * 0.4)
    } else {
        MUTED
    };
    ui.painter()
        .text(paint.center(), egui::Align2::CENTER_CENTER, label, font, color);
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

pub fn nav_item(
    ui: &mut Ui,
    selected: bool,
    icon: &str,
    label: &str,
    accent: Color32,
) -> egui::Response {
    let width = ui.max_rect().width().min(ui.available_width());
    let width = if width.is_finite() && width > 1.0 {
        width
    } else {
        148.0
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
    let (hover, press) = hover_press(ui, response.id, &response);
    let selected_t = ui
        .ctx()
        .animate_bool_responsive(response.id.with("sel"), selected);
    let hover_fill = mix(Color32::TRANSPARENT, ROW_HOVER, hover);
    let selected_fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 40);
    let mut fill = mix(hover_fill, selected_fill, selected_t);
    fill = mix(fill, Color32::from_rgb(42, 48, 58), press * 0.55);
    if fill.a() > 0 {
        ui.painter().rect_filled(rect, 8.0, fill);
    }
    if selected_t > 0.0 {
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height())),
            2.0,
            mix(Color32::TRANSPARENT, accent, selected_t),
        );
    }
    let color = mix(TEXT, accent, selected_t);
    ui.painter().text(
        rect.left_center() + Vec2::new(12.0, 0.0),
        egui::Align2::LEFT_CENTER,
        format!("{icon}  {label}"),
        egui::FontId::proportional(13.5),
        color,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
