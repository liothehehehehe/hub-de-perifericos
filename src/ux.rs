use crate::{
    battery::{Charge, MouseCharge},
    mice::Tab,
};
use eframe::egui::{
    self, Align2, Color32, FontId, Rect, RichText, Stroke, StrokeKind, Vec2, pos2, vec2,
};

pub const BACKGROUND: Color32 = Color32::BLACK;
pub const SIDEBAR: Color32 = Color32::from_rgb(24, 22, 34);
pub const SURFACE: Color32 = Color32::from_rgb(33, 29, 43);
pub const BORDER: Color32 = Color32::from_rgb(75, 65, 88);
pub const TEXT: Color32 = Color32::from_rgb(249, 244, 252);
pub const MUTED: Color32 = Color32::from_rgb(181, 171, 195);
pub const ACCENT: Color32 = Color32::from_rgb(255, 108, 143);
pub const BLUE: Color32 = Color32::from_rgb(200, 171, 255);
pub const GREEN: Color32 = Color32::from_rgb(157, 213, 133);
pub const MOUSE_BUTTONS: [&str; 6] = [
    "Esquerdo",
    "Direito",
    "Roda",
    "Lateral traseiro",
    "Lateral dianteiro",
    "DPI",
];
const SELECTED: Color32 = Color32::from_rgb(67, 39, 58);

pub fn configure(context: &egui::Context) {
    use egui::{CornerRadius, TextStyle};
    let mut style = (*context.style()).clone();
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = SURFACE;
    visuals.extreme_bg_color = SIDEBAR;
    visuals.faint_bg_color = Color32::from_gray(31);
    visuals.selection.bg_fill = SELECTED;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.noninteractive.fg_stroke.color = MUTED;
    visuals.widgets.noninteractive.bg_stroke.color = BORDER;
    for (widget, fill, ink, border) in [
        (&mut visuals.widgets.inactive, SURFACE, TEXT, BORDER),
        (
            &mut visuals.widgets.hovered,
            Color32::from_gray(49),
            TEXT,
            MUTED,
        ),
        (&mut visuals.widgets.active, SELECTED, TEXT, ACCENT),
        (&mut visuals.widgets.open, SELECTED, TEXT, ACCENT),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.fg_stroke.color = ink;
        widget.bg_stroke = Stroke::new(1.0_f32, border);
        widget.corner_radius = CornerRadius::same(12);
        widget.expansion = 0.0;
    }
    visuals.widgets.inactive.bg_fill = Color32::from_gray(70);
    style.visuals = visuals;
    style.spacing.interact_size.y = 30.0;
    style.spacing.item_spacing = vec2(8.0, 8.0);
    style.spacing.button_padding = vec2(9.0, 4.0);
    for (key, size) in [
        (TextStyle::Small, 12.0),
        (TextStyle::Body, 14.0),
        (TextStyle::Button, 14.0),
        (TextStyle::Heading, 22.0),
    ] {
        style.text_styles.insert(key, FontId::proportional(size));
    }
    context.set_style(style);
}

#[derive(Default)]
pub struct WindowActions {
    pub menu: bool,
    pub home: bool,
}

pub fn window_bar(
    context: &egui::Context,
    show_home: bool,
    keyboard_badge: Option<&str>,
) -> WindowActions {
    use egui::ViewportCommand;
    let maximized = context.input(|input| input.viewport().maximized.unwrap_or(false));
    let mut actions = WindowActions::default();
    egui::TopBottomPanel::top("hub-toolbar")
        .frame(egui::Frame::new().fill(SIDEBAR))
        .show(context, |ui| {
            ui.set_height(46.0);
            let bar = ui.max_rect();
            let left = pos2(bar.left() + 12.0, bar.top() + 8.0);
            let menu = Rect::from_min_size(left, vec2(38.0, 30.0));
            let home = Rect::from_min_size(left + vec2(44.0, 0.0), vec2(76.0, 30.0));
            let controls = bar.right() - 135.0;
            let drag = Rect::from_min_max(
                pos2(
                    if show_home {
                        home.right()
                    } else {
                        menu.right()
                    },
                    bar.top(),
                ),
                pos2(controls, bar.bottom()),
            );
            let hit = ui.interact(drag, ui.id().with("move"), egui::Sense::click_and_drag());
            if hit.double_clicked() {
                context.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            } else if hit.drag_started() {
                context.send_viewport_cmd(ViewportCommand::StartDrag);
            }

            let response = ui.put(menu, egui::Button::new("☰").frame(false));
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Menu"));
            actions.menu = response.on_hover_text("Menu · Alt+M").clicked();
            if show_home {
                actions.home = ui
                    .put(home, egui::Button::new("Início").frame(false))
                    .clicked();
            }
            if let Some(label) = keyboard_badge {
                let rect = Rect::from_center_size(
                    pos2(bar.center().x, bar.top() + 22.0),
                    vec2((bar.width() * 0.36).min(350.0), 25.0),
                );
                ui.painter().rect(
                    rect,
                    7,
                    SIDEBAR,
                    Stroke::new(1.0_f32, BORDER),
                    StrokeKind::Inside,
                );
                ui.painter().with_clip_rect(rect.shrink(4.0)).text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(12.0),
                    ACCENT,
                );
            }

            for (index, label, command) in [
                (0, "Minimizar", ViewportCommand::Minimized(true)),
                (
                    1,
                    if maximized { "Restaurar" } else { "Maximizar" },
                    ViewportCommand::Maximized(!maximized),
                ),
                (2, "Fechar", ViewportCommand::Close),
            ] {
                let rect = Rect::from_min_size(
                    pos2(controls + index as f32 * 45.0, bar.top()),
                    vec2(45.0, 36.0),
                );
                let hit = ui.interact(rect, ui.id().with(index), egui::Sense::click());
                hit.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label)
                });
                let painter = ui.painter();
                if hit.hovered() || hit.has_focus() {
                    painter.rect_filled(
                        rect.shrink(3.0),
                        8,
                        if index == 2 {
                            Color32::from_rgb(171, 41, 53)
                        } else {
                            SURFACE
                        },
                    );
                }
                let center = rect.center();
                let stroke = Stroke::new(1.2_f32, if hit.hovered() { TEXT } else { MUTED });
                match index {
                    0 => {
                        painter.line_segment(
                            [center - vec2(5.0, 0.0), center + vec2(5.0, 0.0)],
                            stroke,
                        );
                    }
                    1 if maximized => {
                        let size = vec2(8.0, 8.0);
                        painter.rect_stroke(
                            Rect::from_center_size(center + vec2(2.0, -2.0), size),
                            0,
                            stroke,
                            StrokeKind::Inside,
                        );
                        painter.rect(
                            Rect::from_center_size(center + vec2(-1.0, 1.0), size),
                            0,
                            if hit.hovered() || hit.has_focus() {
                                SURFACE
                            } else {
                                BACKGROUND
                            },
                            stroke,
                            StrokeKind::Inside,
                        );
                    }
                    1 => {
                        painter.rect_stroke(
                            Rect::from_center_size(center, vec2(10.0, 10.0)),
                            0,
                            stroke,
                            StrokeKind::Inside,
                        );
                    }
                    _ => {
                        painter.line_segment(
                            [center - vec2(4.5, 4.5), center + vec2(4.5, 4.5)],
                            stroke,
                        );
                        painter.line_segment(
                            [center + vec2(-4.5, 4.5), center + vec2(4.5, -4.5)],
                            stroke,
                        );
                    }
                }
                if hit.on_hover_text(label).clicked() {
                    context.send_viewport_cmd(command);
                }
            }
        });
    actions
}

pub fn rgb_swatch(ui: &mut egui::Ui, label: &str, rgb: [u8; 3]) {
    let [r, g, b] = rgb;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(19.0, 19.0), egui::Sense::hover());
        ui.painter().rect(
            rect,
            4,
            Color32::from_rgb(r, g, b),
            Stroke::new(1.0_f32, BORDER),
            StrokeKind::Inside,
        );
        ui.label(label);
        ui.monospace(format!("#{r:02X}{g:02X}{b:02X}"));
    });
}

pub fn panel_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(26, 22, 34, 115))
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(24)
        .inner_margin(egui::Margin::same(18))
}

pub fn centered(ui: &mut egui::Ui, max_width: f32, content: impl FnOnce(&mut egui::Ui)) {
    let width = ui.available_width().min(max_width);
    let offset = ((ui.available_width() - width) / 2.0).floor();
    let rect = Rect::from_min_size(
        ui.next_widget_position() + vec2(offset, 0.0),
        vec2(width, ui.available_height()),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.set_width(width);
        content(ui);
    });
}

pub fn device_accent(device: Tab) -> Color32 {
    match device {
        Tab::Kysona => BLUE,
        Tab::Delux => GREEN,
        _ => ACCENT,
    }
}

pub fn selected_fill(accent: Color32) -> Color32 {
    SURFACE.lerp_to_gamma(accent, 0.17)
}

pub fn key_legend(
    painter: &egui::Painter,
    center: egui::Pos2,
    label: &str,
    size: f32,
    color: Color32,
) {
    let direction = match label {
        "←" => vec2(-1.0, 0.0),
        "→" => vec2(1.0, 0.0),
        "↑" => vec2(0.0, -1.0),
        "↓" => vec2(0.0, 1.0),
        _ => {
            painter.text(
                center,
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(size),
                color,
            );
            return;
        }
    };
    let radius = size * 0.40;
    let tip = center + direction * radius;
    let wing = vec2(-direction.y, direction.x) * (radius * 0.65);
    let neck = tip - direction * radius;
    let stroke = Stroke::new(1.2_f32, color);
    painter.line_segment([center - direction * radius, tip], stroke);
    painter.line_segment([neck + wing, tip], stroke);
    painter.line_segment([neck - wing, tip], stroke);
}

pub fn switch_diagram(ui: &mut egui::Ui, actuation: u16) {
    let (area, _) = ui.allocate_exact_size(vec2(112.0, 104.0), egui::Sense::hover());
    let painter = ui.painter();
    let point = |x, y| area.min + vec2(x, y);
    let outline = Stroke::new(1.2_f32, Color32::from_gray(94));
    painter.rect(
        Rect::from_min_max(point(15.0, 49.0), point(97.0, 84.0)),
        7,
        Color32::from_rgb(54, 63, 62),
        outline,
        StrokeKind::Inside,
    );
    painter.rect(
        Rect::from_min_max(point(20.0, 83.0), point(92.0, 92.0)),
        3,
        Color32::from_gray(42),
        outline,
        StrokeKind::Inside,
    );
    painter.rect(
        Rect::from_min_max(point(26.0, 36.0), point(86.0, 79.0)),
        6,
        Color32::from_rgb(88, 104, 101),
        outline,
        StrokeKind::Inside,
    );
    let depth = (f32::from(actuation) / 354.0).clamp(0.0, 1.0) * 21.0;
    painter.rect(
        Rect::from_min_max(point(43.0, 12.0 + depth), point(69.0, 65.0 + depth)),
        4,
        Color32::from_gray(204),
        outline,
        StrokeKind::Inside,
    );
    painter.rect_filled(
        Rect::from_min_max(point(36.0, 12.0 + depth), point(76.0, 20.0 + depth)),
        3,
        Color32::from_gray(234),
    );
    let marker = Stroke::new(1.5_f32, ACCENT);
    let y = 50.0 + depth;
    painter.line_segment([point(13.0, y), point(38.0, y)], marker);
    painter.line_segment([point(74.0, y), point(100.0, y)], marker);
}

pub fn color_wheel(ui: &mut egui::Ui, rgb: &mut [u8; 3]) {
    use egui::ecolor::Hsva;
    use std::f32::consts::TAU;
    let color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let id = ui.id().with("hsv-wheel");
    let mut hsv = ui
        .data(|data| data.get_temp::<(Color32, Hsva)>(id))
        .filter(|(last, _)| *last == color)
        .map_or_else(|| Hsva::from(color), |(_, value)| value);
    let mut changed = false;
    let diameter = ui.available_width().clamp(100.0, 156.0);
    ui.vertical_centered(|ui| {
        let (wheel, hit) =
            ui.allocate_exact_size(vec2(diameter, diameter), egui::Sense::click_and_drag());
        let radius = diameter / 2.0 - 1.0;
        let center = wheel.center();
        if (hit.clicked() || hit.dragged())
            && let Some(pointer) = hit.interact_pointer_pos()
        {
            let delta = pointer - center;
            hsv.h = (delta.y.atan2(delta.x) / TAU).rem_euclid(1.0);
            hsv.s = (delta.length() / radius).clamp(0.0, 1.0);
            if hsv.v == 0.0 {
                hsv.v = 1.0;
            }
            changed = true;
        }
        let mut mesh = egui::Mesh::default();
        let steps = 72;
        mesh.colored_vertex(center, Color32::WHITE);
        for i in 0..steps {
            let hue = i as f32 / steps as f32;
            let angle = hue * TAU;
            let edge = center + vec2(angle.cos(), angle.sin()) * radius;
            mesh.colored_vertex(edge, Color32::from(Hsva::new(hue, 1.0, 1.0, 1.0)));
            mesh.add_triangle(0, 1 + i, 1 + (i + 1) % steps);
        }
        ui.painter().add(egui::Shape::mesh(mesh));
        ui.painter()
            .circle_stroke(center, radius, Stroke::new(1.0_f32, BORDER));
        let angle = hsv.h * TAU;
        let marker = center + vec2(angle.cos(), angle.sin()) * (radius * hsv.s);
        ui.painter()
            .circle_stroke(marker, 5.0, Stroke::new(3.0_f32, Color32::BLACK));
        ui.painter()
            .circle_stroke(marker, 5.0, Stroke::new(1.4_f32, Color32::WHITE));
        hit.on_hover_text("Matiz e saturação")
            .on_hover_cursor(egui::CursorIcon::Crosshair);
        let mut value = (hsv.v * 100.0).round() as u8;
        if ui
            .add(
                egui::Slider::new(&mut value, 0..=100)
                    .text("Luminosidade da cor")
                    .suffix("%"),
            )
            .changed()
        {
            hsv.v = f32::from(value) / 100.0;
            changed = true;
        }
    });
    if changed {
        let updated = Color32::from(hsv);
        *rgb = [updated.r(), updated.g(), updated.b()];
        ui.data_mut(|data| data.insert_temp(id, (updated, hsv)));
    }
}

pub fn section_button(ui: &mut egui::Ui, label: &str, selected: bool, accent: Color32) -> bool {
    let text = RichText::new(label).color(if selected { accent } else { TEXT });
    let button = egui::Button::new(text)
        .frame(selected)
        .min_size(vec2(92.0, 34.0));
    ui.add(if selected {
        button
            .fill(selected_fill(accent))
            .stroke(Stroke::new(1.0_f32, accent))
    } else {
        button
    })
    .clicked()
}

pub fn mouse_portrait(
    ui: &mut egui::Ui,
    photos: &DevicePhotos,
    device: Tab,
    link: DeviceLink,
    selected: Option<&mut usize>,
) {
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 280.0), egui::Sense::hover());
    let tint = if link == DeviceLink::Disconnected {
        Color32::from_white_alpha(158)
    } else {
        Color32::WHITE
    };
    let Some(body) = photos.paint(ui.painter(), device, area.shrink2(vec2(24.0, 8.0)), tint) else {
        return;
    };
    let Some(selected) = selected else { return };
    let accent = device_accent(device);
    let placements = if device == Tab::Kysona {
        [
            (0.26, 0.20),
            (0.74, 0.20),
            (0.50, 0.19),
            (0.08, 0.52),
            (0.08, 0.38),
            (0.50, 0.36),
        ]
    } else {
        [
            (0.26, 0.20),
            (0.74, 0.20),
            (0.50, 0.17),
            (0.08, 0.55),
            (0.08, 0.40),
            (0.50, 0.33),
        ]
    };
    for (index, (x, y)) in placements.into_iter().enumerate() {
        let point = body.min + vec2(body.width() * x, body.height() * y);
        let hitbox = Rect::from_center_size(point, vec2(28.0, 28.0));
        let hit = ui.interact(
            hitbox,
            ui.id().with(("mouse-button", index)),
            egui::Sense::click(),
        );
        hit.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, MOUSE_BUTTONS[index])
        });
        if hit.clicked() {
            *selected = index;
        }
        let active = *selected == index || hit.hovered() || hit.has_focus();
        ui.painter().circle(
            point,
            if active { 10.0 } else { 7.0 },
            if active { accent } else { SIDEBAR },
            Stroke::new(2.0_f32, accent),
        );
        hit.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(MOUSE_BUTTONS[index]);
    }
}

pub fn device_details(
    ui: &mut egui::Ui,
    device: Tab,
    link: DeviceLink,
    charge: Option<MouseCharge>,
) {
    ui.horizontal_wrapped(|ui| {
        let color = if link == DeviceLink::Disconnected {
            Color32::LIGHT_RED
        } else {
            MUTED
        };
        let (rect, _) = ui.allocate_exact_size(vec2(16.0, 18.0), egui::Sense::hover());
        connection_icon(ui.painter(), rect.center(), link, color);
        ui.colored_label(color, link.label());
    });
    if device != Tab::Keyboard {
        let (rect, _) = ui.allocate_exact_size(vec2(74.0, 27.0), egui::Sense::hover());
        paint_battery(ui.painter(), rect, device_accent(device), link, charge);
        ui.colored_label(MUTED, battery_detail(link, charge));
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(30));
    }
}

fn battery_detail(link: DeviceLink, charge: Option<MouseCharge>) -> String {
    if link == DeviceLink::Disconnected {
        "Receptor ou cabo desconectado".into()
    } else {
        charge.map_or_else(
            || "Aguardando leitura da bateria".into(),
            MouseCharge::detail,
        )
    }
}

fn paint_battery(
    painter: &egui::Painter,
    rect: Rect,
    accent: Color32,
    link: DeviceLink,
    charge: Option<MouseCharge>,
) {
    let disconnected = link == DeviceLink::Disconnected;
    let charge = charge.filter(|_| !disconnected);
    let stale = charge.is_some_and(|sample| sample.stale);
    let badge = Color32::from_rgb(35, 39, 44);
    let muted =
        disconnected || stale || charge.is_none_or(|sample| sample.charge == Charge::Unavailable);
    let glyph = if muted {
        badge.lerp_to_gamma(accent, 0.62)
    } else {
        accent
    };
    let stroke = Stroke::new(1.25_f32, glyph);
    painter.rect_filled(rect, 10, badge);
    let at = |x, y| rect.min + vec2(x, y);
    let mouse = Rect::from_min_size(at(7.0, 5.0), vec2(11.0, 15.0));
    painter.rect_stroke(mouse, 5, stroke, StrokeKind::Inside);
    if disconnected {
        painter.line_segment([at(6.0, 19.5), at(19.0, 5.3)], stroke);
    } else {
        painter.line_segment([at(12.5, 6.2), at(12.5, 10.4)], stroke);
    }
    let label = match charge.map(|reading| reading.charge) {
        Some(Charge::Level { level, charging }) => {
            let track =
                Rect::from_min_max(at(22.0, 21.0), pos2(rect.right() - 6.0, rect.top() + 23.0));
            painter.rect_filled(track, 1, Color32::from_gray(70));
            if level > 0 {
                painter.rect_filled(
                    track.with_max_x(
                        track.left() + track.width() * f32::from(level.min(100)) / 100.0,
                    ),
                    1,
                    glyph,
                );
            }
            if charging {
                let x = rect.width() - 8.0;
                painter.add(egui::Shape::line(
                    vec![
                        at(x + 0.8, 6.0),
                        at(x - 2.3, 12.1),
                        at(x + 1.0, 11.7),
                        at(x - 1.0, 17.0),
                    ],
                    stroke,
                ));
            }
            format!("{level}%")
        }
        Some(Charge::Usb) => "USB".into(),
        _ => "—".into(),
    };
    painter.text(
        at(22.0, 11.5),
        Align2::LEFT_CENTER,
        label,
        FontId::monospace(12.0),
        if muted { MUTED } else { TEXT },
    );
}

pub fn button_picker(ui: &mut egui::Ui, selected: &mut usize) {
    ui.label(RichText::new("Botão selecionado").color(MUTED));
    egui::ComboBox::from_id_salt("botao-do-mouse")
        .selected_text(MOUSE_BUTTONS[*selected])
        .show_ui(ui, |ui| {
            for (index, &label) in MOUSE_BUTTONS.iter().enumerate() {
                ui.selectable_value(selected, index, label);
            }
        });
    ui.add_space(8.0);
}

pub fn page_title(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).size(32.0).strong().color(TEXT));
}

pub fn section_title(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).size(20.0).strong().color(TEXT));
}

pub fn card_width(ui: &egui::Ui, total: usize) -> f32 {
    let space = ui.available_width();
    let columns = if space >= 664.0 {
        3
    } else if space >= 428.0 {
        2
    } else {
        1
    };
    let columns = columns.min(total.max(1)) as f32;
    ((space - (columns - 1.0) * ui.spacing().item_spacing.x) / columns - 1.0).max(100.0)
}

fn card(
    ui: &mut egui::Ui,
    label: &str,
    size: Vec2,
    selected: bool,
    enabled: bool,
) -> (Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(
        size,
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let fill = if selected {
        SELECTED
    } else if response.hovered() && enabled {
        Color32::from_gray(43)
    } else {
        SURFACE
    };
    let outline = if selected || response.has_focus() {
        ACCENT
    } else if response.hovered() && enabled {
        MUTED
    } else {
        BORDER
    };
    ui.painter().rect(
        rect,
        25,
        fill,
        Stroke::new(1.0_f32, outline),
        StrokeKind::Inside,
    );
    (
        rect,
        if enabled {
            response.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            response
        },
    )
}

pub struct DevicePhotos([Option<egui::TextureHandle>; 3]);

impl DevicePhotos {
    pub fn load(context: &egui::Context) -> Self {
        Self(
            [
                (
                    "kysona",
                    include_bytes!("../assets/kysona-m600-transparente.png").as_slice(),
                ),
                (
                    "mad68",
                    include_bytes!("../assets/blizzard-white.png").as_slice(),
                ),
                (
                    "delux",
                    include_bytes!("../assets/kysona-m600-transparente.png").as_slice(),
                ),
            ]
            .map(|(name, bytes)| {
                let decoded = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
                    .ok()?
                    .into_rgba8();
                let size = [decoded.width() as usize, decoded.height() as usize];
                Some(context.load_texture(
                    name,
                    egui::ColorImage::from_rgba_unmultiplied(size, decoded.as_raw()),
                    egui::TextureOptions::LINEAR,
                ))
            }),
        )
    }

    pub(crate) fn paint(
        &self,
        painter: &egui::Painter,
        device: Tab,
        area: Rect,
        tint: Color32,
    ) -> Option<Rect> {
        let index = match device {
            Tab::Kysona => 0,
            Tab::Keyboard => 1,
            Tab::Delux => 2,
            Tab::Overview => return None,
        };
        let texture = self.0[index].as_ref()?;
        let source = texture.size_vec2();
        let scale = (area.width() / source.x).min(area.height() / source.y);
        let target = Rect::from_center_size(area.center(), source * scale);
        painter.image(
            texture.id(),
            target,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            tint,
        );
        Some(target)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeviceLink {
    Cable,
    Wireless,
    Disconnected,
    Checking,
}

impl DeviceLink {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cable => "Cabo USB",
            Self::Wireless => "Receptor 2,4 GHz",
            Self::Disconnected => "Desconectado",
            Self::Checking => "Verificando conexão…",
        }
    }
}

fn connection_icon(painter: &egui::Painter, center: egui::Pos2, link: DeviceLink, color: Color32) {
    let stroke = Stroke::new(1.3_f32, color);
    let line = |x, y| center + vec2(x, y);
    match link {
        DeviceLink::Wireless => {
            for radius in [5.0, 8.8] {
                let arc = (0..=8).map(|step| {
                    let angle = (step as f32 - 4.0) * 0.19;
                    line(radius * angle.sin(), 4.5 - radius * angle.cos())
                });
                painter.add(egui::Shape::line(arc.collect(), stroke));
            }
            painter.circle_filled(line(0.0, 4.5), 1.2, color);
        }
        DeviceLink::Cable | DeviceLink::Disconnected => {
            painter.rect_stroke(
                Rect::from_center_size(line(-1.0, 1.0), vec2(8.0, 6.0)),
                1,
                stroke,
                StrokeKind::Inside,
            );
            for x in [-3.0, 1.0] {
                painter.line_segment([line(x, -2.0), line(x, -5.0)], stroke);
            }
            painter.line_segment([line(-1.0, 4.0), line(-1.0, 6.5)], stroke);
            if link == DeviceLink::Disconnected {
                let slash = [line(-7.0, 6.0), line(6.0, -7.0)];
                painter.line_segment(slash, Stroke::new(4.0_f32, SURFACE));
                painter.line_segment(slash, stroke);
            }
        }
        DeviceLink::Checking => {
            painter.circle_stroke(center, 5.2, stroke);
            painter.line_segment([center, line(0.0, -2.5)], stroke);
            painter.line_segment([center, line(2.0, 0.0)], stroke);
        }
    }
}

pub fn device_card(
    ui: &mut egui::Ui,
    photos: &DevicePhotos,
    device: Tab,
    width: f32,
    link: DeviceLink,
    charge: Option<MouseCharge>,
    backdrop: impl FnOnce(&egui::Painter, Rect, bool),
) -> bool {
    let title = device.label();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 375.0), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
    backdrop(ui.painter(), rect, response.hovered());
    if response.has_focus() || response.hovered() {
        ui.painter().rect_stroke(
            rect,
            25,
            Stroke::new(1.0_f32, Color32::from_white_alpha(64)),
            StrokeKind::Inside,
        );
    }
    let painter = ui.painter();
    let (accent, index) = match device {
        Tab::Kysona => (BLUE, 0),
        Tab::Keyboard => (ACCENT, 1),
        Tab::Delux => (GREEN, 2),
        Tab::Overview => return false,
    };
    painter.rect_filled(
        Rect::from_min_size(rect.min + vec2(18.0, 21.0), vec2(3.0, 22.0)),
        2,
        accent,
    );
    painter.with_clip_rect(rect.shrink(12.0)).text(
        rect.min + vec2(30.0, 20.0),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(21.0),
        TEXT,
    );
    let status_color = if link == DeviceLink::Disconnected {
        Color32::from_rgb(242, 169, 155)
    } else {
        MUTED
    };
    connection_icon(painter, rect.min + vec2(25.0, 58.0), link, status_color);
    painter.with_clip_rect(rect.shrink(12.0)).text(
        rect.min + vec2(39.0, 58.0),
        Align2::LEFT_CENTER,
        link.label(),
        FontId::proportional(12.0),
        status_color,
    );
    let mouse = matches!(device, Tab::Kysona | Tab::Delux);
    let photo = Rect::from_min_max(
        rect.min + vec2(16.0, 78.0),
        pos2(
            rect.right() - 16.0,
            rect.bottom() - if mouse { 94.0 } else { 46.0 },
        ),
    );
    if let Some(texture) = &photos.0[index] {
        let source = texture.size_vec2();
        let scale = (photo.width() / source.x).min(photo.height() / source.y);
        let target = Rect::from_center_size(photo.center(), source * scale);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let tint = if link == DeviceLink::Disconnected && device != Tab::Keyboard {
            Color32::from_white_alpha(181)
        } else {
            Color32::WHITE
        };
        painter.image(texture.id(), target, uv, tint);
    } else {
        painter.text(
            photo.center(),
            Align2::CENTER_CENTER,
            "Foto indisponível",
            FontId::proportional(13.0),
            MUTED,
        );
    }
    if mouse {
        let badge = Rect::from_center_size(
            pos2(rect.center().x, rect.bottom() - 71.0),
            vec2(74.0, 27.0),
        );
        paint_battery(painter, badge, accent, link, charge);
        painter.with_clip_rect(rect.shrink(8.0)).text(
            pos2(rect.center().x, rect.bottom() - 46.0),
            Align2::CENTER_CENTER,
            battery_detail(link, charge),
            FontId::proportional(11.0),
            MUTED,
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(30));
    }
    let pos = pos2(rect.right() - 18.0, rect.bottom() - 26.0);
    painter.text(
        pos - vec2(14.0, 0.0),
        Align2::RIGHT_CENTER,
        "Abrir ajustes",
        FontId::proportional(12.0),
        MUTED,
    );
    painter.line_segment([pos + vec2(-4.0, -4.0), pos], Stroke::new(1.4_f32, accent));
    painter.line_segment([pos, pos + vec2(-4.0, 4.0)], Stroke::new(1.4_f32, accent));
    response.clicked()
}
pub fn profile_card(
    ui: &mut egui::Ui,
    width: f32,
    name: &str,
    bind: &str,
    active: bool,
    enabled: bool,
) -> bool {
    let (rect, response) = card(ui, name, vec2(width, 74.0), active, enabled);
    let painter = ui.painter().with_clip_rect(rect.shrink(10.0));
    let indicator = if active {
        "Ativo"
    } else if bind.is_empty() {
        "Sem atalho"
    } else {
        bind
    };
    painter.text(
        rect.min + vec2(13.0, 13.0),
        Align2::LEFT_TOP,
        name,
        FontId::proportional(17.0),
        if enabled || active { TEXT } else { MUTED },
    );
    painter.text(
        rect.min + vec2(13.0, 41.0),
        Align2::LEFT_TOP,
        indicator,
        FontId::proportional(12.0),
        if active { ACCENT } else { MUTED },
    );
    if active && !bind.is_empty() {
        painter.text(
            pos2(rect.right() - 13.0, rect.top() + 41.0),
            Align2::RIGHT_TOP,
            bind,
            FontId::proportional(12.0),
            MUTED,
        );
    }
    response.clicked()
}
