//! 与 Android 端一致的 egui 主题与通用组件（#0089FF 扁平风格）。

use eframe::egui::{self, Color32, Frame, Margin, RichText, Stroke, Ui, Vec2};

pub const PRIMARY: Color32 = Color32::from_rgb(0, 137, 255);
pub const SURFACE_VARIANT: Color32 = Color32::from_rgb(245, 245, 245);
pub const STATUS_OK: Color32 = Color32::from_rgb(46, 125, 50);
pub const STATUS_ERROR: Color32 = Color32::from_rgb(198, 40, 40);
pub const ON_PRIMARY: Color32 = Color32::WHITE;
pub const TEXT_MUTED: Color32 = Color32::from_rgb(117, 117, 117);

/// 内容区最小/最大宽度与宽屏断点。
pub const CONTENT_MIN_WIDTH: f32 = 320.0;
pub const CONTENT_MAX_WIDTH: f32 = 1200.0;
pub const WIDE_BREAKPOINT: f32 = 820.0;
pub const HORIZONTAL_PADDING: f32 = 16.0;

/// 根据可用宽度计算内容区宽度（随窗口缩放，带上限）。
pub fn content_width(available: f32) -> f32 {
    (available - HORIZONTAL_PADDING * 2.0).clamp(CONTENT_MIN_WIDTH, CONTENT_MAX_WIDTH)
}

pub fn is_wide_layout(available_width: f32) -> bool {
    available_width >= WIDE_BREAKPOINT
}

/// 居中自适应内容列。
pub fn centered_column<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui, f32) -> R) -> R {
    let width = content_width(ui.available_width());
    ui.vertical_centered(|ui| {
        ui.set_width(width);
        add_contents(ui, width)
    })
    .inner
}

/// 启动/停止等并排按钮。
pub fn action_button_row(ui: &mut Ui, start_label: &str, stop_label: &str) -> (bool, bool) {
    let mut start = false;
    let mut stop = false;
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 8.0) / 2.0;
        if ui
            .add(
                egui::Button::new(RichText::new(start_label).color(ON_PRIMARY))
                    .fill(PRIMARY)
                    .min_size(Vec2::new(w, 40.0)),
            )
            .clicked()
        {
            start = true;
        }
        if ui
            .add(
                egui::Button::new(RichText::new(stop_label).color(PRIMARY))
                    .fill(Color32::WHITE)
                    .stroke(Stroke::new(1.0_f32, PRIMARY))
                    .min_size(Vec2::new(w, 40.0)),
            )
            .clicked()
        {
            stop = true;
        }
    });
    (start, stop)
}

/// 应用 Material 风格浅色主题。
pub fn setup_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::light();
    visuals.window_fill = Color32::WHITE;
    visuals.panel_fill = Color32::WHITE;
    visuals.extreme_bg_color = SURFACE_VARIANT;
    visuals.widgets.noninteractive.bg_fill = SURFACE_VARIANT;
    visuals.widgets.inactive.bg_fill = Color32::WHITE;
    visuals.widgets.inactive.weak_bg_fill = SURFACE_VARIANT;
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(230, 243, 255);
    visuals.widgets.active.bg_fill = PRIMARY;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, ON_PRIMARY);
    visuals.selection.bg_fill = PRIMARY.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0_f32, PRIMARY);
    visuals.widgets.inactive.rounding = egui::Rounding::same(6.0);
    visuals.widgets.active.rounding = egui::Rounding::same(6.0);
    ctx.set_visuals(visuals);
}

pub fn primary_top_frame() -> Frame {
    Frame::none()
        .fill(PRIMARY)
        .inner_margin(Margin::symmetric(16.0, 10.0))
}

pub fn bottom_nav_frame() -> Frame {
    Frame::none()
        .fill(Color32::WHITE)
        .inner_margin(Margin::symmetric(8.0, 6.0))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(224, 224, 224)))
}

pub fn outlined_field_frame() -> Frame {
    Frame::none()
        .fill(Color32::WHITE)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(189, 189, 189)))
        .inner_margin(Margin::symmetric(10.0, 8.0))
        .rounding(egui::Rounding::same(6.0))
}

/// 顶栏文字按钮（白字、无底色）。
pub fn top_bar_button(ui: &mut Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(ON_PRIMARY).size(14.0))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE),
    )
}

/// 扁平分区标题 + 分隔线，对应 Android `FlatSection`。
pub fn flat_section<R>(ui: &mut Ui, title: &str, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(8.0);
    ui.label(RichText::new(title).color(PRIMARY).size(16.0).strong());
    ui.add_space(8.0);
    let result = add_contents(ui);
    ui.add_space(12.0);
    ui.separator();
    result
}

/// 带标签的多行输入框。
pub fn multiline_field(ui: &mut Ui, label: &str, text: &mut String, rows: usize) {
    ui.label(RichText::new(label).size(13.0).color(TEXT_MUTED));
    ui.add_space(4.0);
    outlined_field_frame().show(ui, |ui| {
        ui.add(
            egui::TextEdit::multiline(text)
                .desired_width(f32::INFINITY)
                .desired_rows(rows)
                .frame(false),
        );
    });
    ui.add_space(8.0);
}

/// 单行输入框。
pub fn singleline_field(ui: &mut Ui, label: &str, text: &mut String) {
    ui.label(RichText::new(label).size(13.0).color(TEXT_MUTED));
    ui.add_space(4.0);
    outlined_field_frame().show(ui, |ui| {
        ui.add(
            egui::TextEdit::singleline(text)
                .desired_width(f32::INFINITY)
                .frame(false),
        );
    });
    ui.add_space(8.0);
}

/// 主色填充按钮（撑满当前行宽）。
pub fn primary_button(ui: &mut Ui, label: &str, enabled: bool) -> egui::Response {
    primary_button_sized(ui, label, enabled, ui.available_width())
}

pub fn primary_button_sized(ui: &mut Ui, label: &str, enabled: bool, width: f32) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).color(ON_PRIMARY))
            .fill(if enabled { PRIMARY } else { Color32::GRAY })
            .min_size(Vec2::new(width, 36.0)),
    )
}

/// 描边按钮（撑满当前行宽）。
pub fn outlined_button(ui: &mut Ui, label: &str) -> egui::Response {
    outlined_button_sized(ui, label, ui.available_width())
}

pub fn outlined_button_sized(ui: &mut Ui, label: &str, width: f32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(PRIMARY))
            .fill(Color32::WHITE)
            .stroke(Stroke::new(1.0_f32, PRIMARY))
            .min_size(Vec2::new(width, 36.0)),
    )
}

/// 底部导航项（指定宽度，用于均分底栏）。
pub fn bottom_nav_item(ui: &mut Ui, label: &str, selected: bool, width: f32) -> egui::Response {
    let color = if selected { PRIMARY } else { TEXT_MUTED };
    ui.add(
        egui::Button::new(RichText::new(label).color(color).size(14.0))
            .fill(if selected {
                PRIMARY.gamma_multiply(0.12)
            } else {
                Color32::TRANSPARENT
            })
            .stroke(Stroke::NONE)
            .min_size(Vec2::new(width, 40.0)),
    )
}

/// 配置 JSON 弹窗：文本区可滚动，底部按钮始终可见。
pub fn config_json_dialog(
    ctx: &egui::Context,
    open: &mut bool,
    text: &mut String,
    import_mode: bool,
    mut on_import: impl FnMut(),
) {
    if !*open {
        return;
    }
    let screen = ctx.screen_rect();
    let w = (screen.width() * 0.55).clamp(420.0, 900.0);
    let h = (screen.height() * 0.75).clamp(320.0, 720.0);

    let mut window_open = *open;
    let mut request_close = false;
    egui::Window::new("配置 JSON")
        .open(&mut window_open)
        .collapsible(false)
        .resizable(true)
        .default_size([w, h])
        .show(ctx, |ui| {
            let button_h = 44.0;
            let scroll_h = (ui.available_height() - button_h).max(120.0);
            egui::ScrollArea::vertical()
                .auto_shrink([false; 2])
                .max_height(scroll_h)
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.add(
                        egui::TextEdit::multiline(text)
                            .desired_width(f32::INFINITY)
                            .font(egui::TextStyle::Monospace),
                    );
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if import_mode {
                    if ui.button("导入").clicked() {
                        on_import();
                    }
                }
                if ui.button("关闭").clicked() {
                    request_close = true;
                }
            });
        });
    *open = window_open && !request_close;
}

/// 运行日志区；`max_height` 随窗口高度自适应。
pub fn log_panel(ui: &mut Ui, title: &str, logs: &mut Vec<String>, max_height: f32) {
    let log_h = max_height.clamp(140.0, 520.0);
    ui.add_space(16.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("运行日志 · {title}")).size(14.0).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("清空").clicked() {
                logs.clear();
            }
        });
    });
    ui.add_space(6.0);
    Frame::none()
        .fill(SURFACE_VARIANT)
        .inner_margin(Margin::same(12.0))
        .rounding(egui::Rounding::same(6.0))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .max_height(log_h)
                .auto_shrink([false; 2])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if logs.is_empty() {
                        ui.label(RichText::new("暂无日志").monospace().size(12.0).color(TEXT_MUTED));
                    } else {
                        for line in logs.iter() {
                            ui.label(RichText::new(line).monospace().size(12.0));
                        }
                    }
                });
        });
}
