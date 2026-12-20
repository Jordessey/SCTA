use eframe::egui::{
    self, Button, Color32, FontId, Frame, Label, Margin, RichText, ScrollArea, Stroke, TextStyle,
    Ui, Vec2,
};

pub const BACKGROUND: Color32 = Color32::from_rgb(23, 23, 25);
pub const SIDEBAR: Color32 = Color32::from_rgb(28, 28, 31);
pub const SURFACE: Color32 = Color32::from_rgb(33, 33, 36);
pub const FIELD: Color32 = Color32::from_rgb(26, 26, 29);
pub const BORDER: Color32 = Color32::from_rgb(53, 53, 59);
pub const TEXT: Color32 = Color32::from_rgb(239, 235, 233);
pub const MUTED: Color32 = Color32::from_rgb(165, 160, 163);
pub const ACCENT: Color32 = Color32::from_rgb(255, 161, 95);
pub const ACCENT_SURFACE: Color32 = Color32::from_rgb(63, 43, 32);
pub const SUCCESS: Color32 = Color32::from_rgb(151, 210, 172);
pub const ERROR: Color32 = Color32::from_rgb(255, 143, 130);
pub const ROW_HEIGHT: f32 = 35.;

pub fn install(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut style = egui::Style::default();
    style.spacing.item_spacing = Vec2::new(10., 8.);
    style.spacing.button_padding = Vec2::new(12., 6.);
    style.spacing.interact_size = Vec2::new(42., 30.);
    style.spacing.indent = 16.;
    style.spacing.scroll = egui::style::ScrollStyle {
        bar_width: 7.,
        bar_inner_margin: 6.,
        handle_min_length: 32.,
        foreground_color: true,
        ..egui::style::ScrollStyle::solid()
    };
    style.text_styles = [
        (TextStyle::Small, FontId::proportional(12.)),
        (TextStyle::Body, FontId::proportional(14.)),
        (TextStyle::Button, FontId::proportional(14.)),
        (TextStyle::Heading, FontId::proportional(28.)),
        (TextStyle::Monospace, FontId::monospace(13.)),
    ]
    .into();

    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = BACKGROUND;
    v.window_fill = SURFACE;
    v.extreme_bg_color = FIELD;
    v.faint_bg_color = SIDEBAR;
    v.code.bg_color = FIELD;
    v.weak_text_color = Some(MUTED);
    v.hyperlink_color = ACCENT;
    v.warn_fg_color = ACCENT;
    v.error_fg_color = ERROR;
    v.selection.bg_fill = ACCENT_SURFACE;
    v.selection.stroke = Stroke::new(1_f32, ACCENT);
    for (widget, fill, foreground, border) in [
        (&mut v.widgets.noninteractive, SURFACE, TEXT, BORDER),
        (
            &mut v.widgets.inactive,
            Color32::from_rgb(43, 43, 48),
            TEXT,
            BORDER,
        ),
        (
            &mut v.widgets.hovered,
            Color32::from_rgb(56, 54, 58),
            TEXT,
            MUTED,
        ),
        (&mut v.widgets.active, ACCENT_SURFACE, ACCENT, ACCENT),
        (
            &mut v.widgets.open,
            Color32::from_rgb(47, 45, 49),
            TEXT,
            BORDER,
        ),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.fg_stroke = Stroke::new(1_f32, foreground);
        widget.bg_stroke = Stroke::new(1_f32, border);
        widget.corner_radius = 7.into();
        widget.expansion = 0.;
    }
    v.window_stroke = Stroke::new(1_f32, BORDER);
    v.window_corner_radius = 9.into();
    ctx.set_style_of(egui::Theme::Dark, style);
}

pub fn primary(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).color(BACKGROUND).strong())
        .fill(ACCENT)
        .stroke(Stroke::NONE)
}

pub fn card<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1_f32, BORDER))
        .corner_radius(10)
        .inner_margin(14)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            content(ui)
        })
        .inner
}

pub fn section(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).size(17.).strong());
}

pub fn field(text: &mut String, width: f32) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text)
        .desired_width(width - 16.)
        .min_size(Vec2::new(width, 30.))
        .margin(Margin::symmetric(8, 5))
}

pub fn list_scroll() -> ScrollArea {
    ScrollArea::vertical().auto_shrink([false, false])
}

pub fn table_row(ui: &mut Ui, index: Option<usize>, values: [RichText; 3], copy: Option<String>) {
    let fill = match index {
        None => SURFACE,
        Some(index) if index.is_multiple_of(2) => SIDEBAR,
        Some(_) => BACKGROUND,
    };
    Frame::new()
        .fill(fill)
        .inner_margin(Margin::symmetric(12, 0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 2. * ui.spacing().item_spacing.x).max(0.);
                for (column, (value, fraction)) in
                    values.into_iter().zip([0.5, 0.3, 0.2]).enumerate()
                {
                    let cell = Vec2::new(width * fraction, ROW_HEIGHT);
                    let command = copy.as_ref().filter(|_| column == 0);
                    let response = ui
                        .allocate_ui_with_layout(
                            cell,
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_size(cell);
                                let label = Label::new(value).truncate();
                                ui.add(if command.is_some() {
                                    label.sense(egui::Sense::click())
                                } else {
                                    label
                                })
                            },
                        )
                        .inner;
                    if let Some(command) = command
                        && response
                            .on_hover_text(format!("Copy {command}"))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                    {
                        ui.ctx().copy_text(command.to_owned());
                    }
                }
            });
        });
}

pub fn table_header(ui: &mut Ui, headings: [&str; 3]) {
    table_row(
        ui,
        None,
        headings.map(|label| RichText::new(label).size(12.).color(MUTED).strong()),
        None,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_rows_keep_the_scroll_area_at_the_right_edge() {
        let ctx = egui::Context::default();
        install(&ctx);
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(790., 500.),
                )),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let right_edge = ui.available_rect_before_wrap().right();
                    let output = list_scroll().show_rows(ui, ROW_HEIGHT, 100, |ui, rows| {
                        for _ in rows {
                            ui.label("Tap");
                        }
                    });
                    assert!(right_edge - output.inner_rect.right() <= 14.);
                });
            },
        );
        output.drop_without_applying_deltas();
    }
}
