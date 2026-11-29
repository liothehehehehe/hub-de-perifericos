#![windows_subsystem = "windows"]

mod app_icon;
mod battery;
mod blizzard;
mod mice;
mod ux;

use battery::{Charge, MouseCharge};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};
use mice::Tab;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    process::Command,
    sync::mpsc,
    time::{Duration, Instant},
};
use ux::DeviceLink;
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn},
    UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{GetWindowRect, IsZoomed},
    },
};

const TITLE: &str = "HUB · Blizzard + Kysona";
const FADE: Duration = Duration::from_millis(430);

struct Scene {
    original: egui::TextureHandle,
    blurred: egui::TextureHandle,
}

struct Artwork([Option<Scene>; 3]);

impl Artwork {
    fn load(ctx: &egui::Context) -> Self {
        let files: [&[u8]; 3] = [
            include_bytes!("../assets/ink-city.png"),
            include_bytes!("../assets/ink-passage.png"),
            include_bytes!("../assets/ink-dunes.png"),
        ];
        Self(std::array::from_fn(|index| {
            let img = image::load_from_memory_with_format(files[index], image::ImageFormat::Png)
                .ok()?
                .into_rgba8();
            let small =
                image::imageops::resize(&img, 420, 236, image::imageops::FilterType::Triangle);
            let blur = image::imageops::blur(&small, 5.5);
            let texture = |label, pixels: &image::RgbaImage| {
                ctx.load_texture(
                    format!("ink-scene-{index}-{label}"),
                    egui::ColorImage::from_rgba_unmultiplied(
                        [pixels.width() as usize, pixels.height() as usize],
                        pixels.as_raw(),
                    ),
                    egui::TextureOptions::LINEAR,
                )
            };
            Some(Scene {
                original: texture("original", &img),
                blurred: texture("blurred", &blur),
            })
        }))
    }

    fn scene(&self, tab: Tab) -> Option<&Scene> {
        let index = match tab {
            Tab::Overview => 0,
            Tab::Keyboard => 1,
            Tab::Kysona => 2,
            Tab::Delux => return None,
        };
        self.0[index].as_ref()
    }
}

impl Scene {
    fn uv(&self, area: Rect, sample: Rect) -> Rect {
        let size = self.original.size_vec2();
        let scale = (area.width() / size.x).max(area.height() / size.y);
        let image = Rect::from_center_size(area.center(), size * scale);
        let project = |point: egui::Pos2| {
            let uv = (point - image.min) / image.size();
            pos2(uv.x, uv.y)
        };
        Rect::from_min_max(project(sample.min), project(sample.max))
    }

    fn paint(&self, ui: &egui::Ui, area: Rect) {
        ui.painter().image(
            self.original.id(),
            area,
            self.uv(area, area),
            Color32::from_rgb(127, 118, 138),
        );
    }

    fn frosted(&self, painter: &egui::Painter, area: Rect, card: Rect, hovered: bool) {
        let tint = if hovered {
            Color32::from_rgb(153, 141, 164)
        } else {
            Color32::from_rgb(142, 132, 151)
        };
        painter.add(
            egui::epaint::RectShape::filled(card, 25, tint)
                .with_texture(self.blurred.id(), self.uv(area, card)),
        );
        painter.rect_filled(card, 25, Color32::from_rgba_unmultiplied(20, 16, 27, 27));
    }
}

struct Transition {
    target: Tab,
    started: Instant,
}

fn round_window(frame: &eframe::Frame, previous: &mut Option<(i32, i32, i32)>) {
    let Ok(handle) = frame.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = handle.hwnd.get() as windows_sys::Win32::Foundation::HWND;
    // The frame owns the HWND. Windows takes ownership of the region only on success.
    unsafe {
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return;
        }
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        let diameter = if IsZoomed(hwnd) != 0 {
            0
        } else {
            (42 * GetDpiForWindow(hwnd).max(96) / 96) as i32
        };
        let size = (width, height, diameter);
        if *previous == Some(size) || width <= 0 || height <= 0 {
            return;
        }
        if diameter == 0 {
            if SetWindowRgn(hwnd, std::ptr::null_mut(), 1) != 0 {
                *previous = Some(size);
            }
            return;
        }
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter);
        if !region.is_null() {
            if SetWindowRgn(hwnd, region, 1) != 0 {
                *previous = Some(size);
            } else {
                DeleteObject(region);
            }
        }
    }
}

#[derive(Default)]
struct Status {
    mouse: Option<DeviceLink>,
    charge: Option<MouseCharge>,
    keyboard: Option<bool>,
}

fn read_status() -> Status {
    let mouse = mice::connections().map(|[kysona, _]| match kysona {
        Some(true) => DeviceLink::Cable,
        Some(false) => DeviceLink::Wireless,
        None => DeviceLink::Disconnected,
    });
    let charge = mice::batteries()
        .and_then(|items| {
            items
                .into_iter()
                .find(|reading| reading.id == "kysona-m600")
        })
        .map(|reading| MouseCharge {
            wired: reading.connection == "Cabo USB",
            charge: reading.charge,
            stale: reading.stale,
            measured_at: reading.measured_at,
        });
    Status {
        mouse,
        charge,
        keyboard: blizzard::present(),
    }
}

struct Hub {
    tab: Tab,
    transition: Option<Transition>,
    entrance: Instant,
    window_shape: Option<(i32, i32, i32)>,
    artwork: Artwork,
    photos: ux::DevicePhotos,
    mouse: mice::Panel,
    keyboard: blizzard::Panel,
    status: Status,
    scan: Option<mpsc::Receiver<Status>>,
    next_scan: Instant,
}

impl Hub {
    fn new(ctx: &egui::Context) -> Self {
        ux::configure(ctx);
        Self {
            tab: Tab::Overview,
            transition: None,
            entrance: Instant::now(),
            window_shape: None,
            artwork: Artwork::load(ctx),
            photos: ux::DevicePhotos::load(ctx),
            mouse: Default::default(),
            keyboard: Default::default(),
            status: Default::default(),
            scan: None,
            next_scan: Instant::now(),
        }
    }

    fn navigate(&mut self, tab: Tab, ctx: &egui::Context) {
        if self.tab != tab && self.transition.is_none() {
            self.transition = Some(Transition {
                target: tab,
                started: Instant::now(),
            });
            ctx.request_repaint();
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(scan) = &self.scan {
            match scan.try_recv() {
                Ok(mut current) => {
                    if current.mouse == self.status.mouse
                        && current.mouse != Some(DeviceLink::Disconnected)
                        && !current
                            .charge
                            .is_some_and(|charge| matches!(charge.charge, Charge::Level { .. }))
                        && let Some(mut old) = self
                            .status
                            .charge
                            .filter(|charge| matches!(charge.charge, Charge::Level { .. }))
                    {
                        old.stale = true;
                        current.charge = Some(old);
                    }
                    if current.charge.is_some_and(|charge| {
                        !charge.stale && matches!(charge.charge, Charge::Level { .. })
                    }) {
                        self.mouse.awake();
                    }
                    self.status = current;
                    self.scan = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.scan = None,
                Err(mpsc::TryRecvError::Empty) => return,
            }
        }
        let now = Instant::now();
        if now >= self.next_scan {
            self.next_scan = now + Duration::from_secs(4);
            let (sender, receiver) = mpsc::channel();
            let context = ctx.clone();
            std::thread::spawn(move || {
                let _ = sender.send(read_status());
                context.request_repaint();
            });
            self.scan = Some(receiver);
        } else {
            ctx.request_repaint_after(self.next_scan - now);
        }
    }

    fn overview(&self, ui: &mut egui::Ui, area: Rect) -> Option<Tab> {
        let mut chosen = None;
        ux::centered(ui, 1180.0, |ui| {
            ui.add_space(12.0);
            ui.heading(
                egui::RichText::new("Periféricos")
                    .size(32.0)
                    .color(ux::TEXT)
                    .strong(),
            );
            ui.add_space(14.0);
            let gap = 16.0;
            let width = ui.available_width() - gap;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (tab, fraction, link, charge) in [
                    (Tab::Keyboard, 0.66, self.keyboard_link(), None),
                    (
                        Tab::Kysona,
                        0.34,
                        self.status.mouse.unwrap_or(DeviceLink::Checking),
                        self.status.charge,
                    ),
                ] {
                    if ux::device_card(
                        ui,
                        &self.photos,
                        tab,
                        (fraction * width).floor(),
                        link,
                        charge,
                        |painter, card, hovered| {
                            if let Some(scene) = self.artwork.scene(Tab::Overview) {
                                scene.frosted(painter, area, card, hovered);
                            } else {
                                painter.rect_filled(card, 25, ux::SURFACE);
                            }
                        },
                    ) {
                        chosen = Some(tab);
                    }
                }
            });
        });
        chosen
    }

    fn keyboard_link(&self) -> DeviceLink {
        match self.status.keyboard {
            Some(true) => DeviceLink::Cable,
            Some(false) => DeviceLink::Disconnected,
            None => DeviceLink::Checking,
        }
    }
}

impl eframe::App for Hub {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        round_window(frame, &mut self.window_shape);
        let progress = self.transition.as_ref().map_or(1.0, |transition| {
            (transition.started.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.0)
        });
        if let Some(transition) = &self.transition {
            if progress >= 0.5 {
                self.tab = transition.target;
            }
            if progress >= 1.0 {
                self.transition = None;
            }
        }
        self.poll(ctx);
        let link = self.status.mouse.unwrap_or(DeviceLink::Checking);
        self.mouse
            .poll(Tab::Kysona, ctx, link, self.tab == Tab::Kysona);

        let actions = ux::window_bar(ctx, self.tab != Tab::Overview, None);
        if actions.home {
            self.navigate(Tab::Overview, ctx);
        }

        let mut selected = None;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(ux::BACKGROUND)
                    .inner_margin(egui::Margin::symmetric(26, 20)),
            )
            .show(ctx, |ui| {
                let area = ui.max_rect().expand2(vec2(26.0, 20.0));
                if let Some(scene) = self.artwork.scene(self.tab) {
                    scene.paint(ui, area);
                }
                ui.scope(|ui| match self.tab {
                    Tab::Overview => selected = self.overview(ui, area),
                    Tab::Kysona => {
                        self.mouse
                            .show(Tab::Kysona, ui, &self.photos, link, self.status.charge)
                    }
                    Tab::Keyboard => {
                        let keyboard_link = self.keyboard_link();
                        self.keyboard.show(ui, &self.photos, keyboard_link);
                    }
                    Tab::Delux => {}
                });
            });

        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            selected = Some(Tab::Overview);
        }
        if actions.menu {
            let id = egui::Id::new("navigation-menu");
            let open = ctx.data(|data| data.get_temp::<bool>(id).unwrap_or(false));
            ctx.data_mut(|data| data.insert_temp(id, !open));
        }
        let menu = egui::Id::new("navigation-menu");
        if ctx.data(|data| data.get_temp::<bool>(menu).unwrap_or(false)) {
            egui::Area::new(egui::Id::new("navigation-drawer"))
                .fixed_pos(pos2(14.0, 48.0))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    ux::panel_frame().show(ui, |ui| {
                        ui.set_min_width(165.0);
                        for tab in [Tab::Overview, Tab::Keyboard, Tab::Kysona] {
                            if ui.selectable_label(tab == self.tab, tab.label()).clicked() {
                                selected = Some(tab);
                                ctx.data_mut(|data| data.insert_temp(menu, false));
                            }
                        }
                    });
                });
        }
        if let Some(tab) = selected {
            self.navigate(tab, ctx);
        }
        let opening = (self.entrance.elapsed().as_secs_f32() / 0.26).min(1.0);
        let shade = if progress < 1.0 {
            (1.0 - (2.0 * progress - 1.0).abs()).clamp(0.0, 1.0)
        } else {
            1.0 - opening
        };
        if shade > 0.0 {
            let eased = shade * shade * (3.0 - 2.0 * shade);
            ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::new("transition"),
            ))
            .rect_filled(
                ctx.screen_rect(),
                0,
                Color32::from_rgba_unmultiplied(13, 10, 18, (255.0 * eased) as u8),
            );
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}

struct Splash {
    started: Instant,
    launched: bool,
    error: Option<String>,
}

impl eframe::App for Splash {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let elapsed = self.started.elapsed().as_secs_f32();
        let entrance = (elapsed / 0.34).clamp(0.0, 1.0);
        let exit = if self.launched {
            ((1.24 - elapsed) / 0.24).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let opacity = entrance * entrance * (3.0 - 2.0 * entrance) * exit;

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let rect = ui.max_rect().shrink(2.0);
                let alpha = |value: u8| (f32::from(value) * opacity) as u8;
                let painter = ui.painter();
                painter.rect(
                    rect,
                    26,
                    Color32::from_black_alpha(alpha(253)),
                    Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_unmultiplied(86, 74, 94, alpha(180)),
                    ),
                    StrokeKind::Inside,
                );
                let center = rect.center() + vec2(0.0, -8.0);
                painter.text(
                    center,
                    Align2::CENTER_CENTER,
                    "HUB",
                    FontId::proportional(61.0),
                    Color32::from_white_alpha(alpha(255)),
                );
                let line = (elapsed / 0.95).clamp(0.0, 1.0) * 62.0;
                painter.rect_filled(
                    Rect::from_center_size(center + vec2(0.0, 48.0), Vec2::new(line, 3.0)),
                    2,
                    Color32::from_rgba_unmultiplied(255, 108, 143, alpha(235)),
                );
                if let Some(error) = &self.error {
                    painter.text(
                        center + vec2(0.0, 71.0),
                        Align2::CENTER_CENTER,
                        error,
                        FontId::proportional(12.0),
                        Color32::LIGHT_RED,
                    );
                }
            });
        if elapsed >= 0.97 && !self.launched && self.error.is_none() {
            match std::env::current_exe().and_then(|exe| Command::new(exe).arg("--hub").spawn()) {
                Ok(_) => self.launched = true,
                Err(error) => self.error = Some(format!("Não consegui abrir o hub. {error}")),
            }
        }
        if (self.launched && elapsed >= 1.24)
            || ctx.input(|input| input.key_pressed(egui::Key::Escape))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if self.error.is_none() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}

fn main() -> eframe::Result<()> {
    let direct = std::env::args().any(|argument| argument == "--hub");
    let icon = app_icon::load();
    let icon = egui::IconData {
        width: icon.width(),
        height: icon.height(),
        rgba: icon.into_raw(),
    };
    let viewport = egui::ViewportBuilder::default()
        .with_icon(icon)
        .with_decorations(false);
    if direct {
        eframe::run_native(
            TITLE,
            eframe::NativeOptions {
                viewport: viewport
                    .with_inner_size([1100.0, 720.0])
                    .with_min_inner_size([900.0, 620.0]),
                centered: true,
                ..Default::default()
            },
            Box::new(|cc| Ok(Box::new(Hub::new(&cc.egui_ctx)))),
        )
    } else {
        eframe::run_native(
            "HUB",
            eframe::NativeOptions {
                viewport: viewport
                    .with_inner_size([440.0, 220.0])
                    .with_resizable(false)
                    .with_transparent(true)
                    .with_taskbar(false),
                centered: true,
                ..Default::default()
            },
            Box::new(|_| {
                Ok(Box::new(Splash {
                    started: Instant::now(),
                    launched: false,
                    error: None,
                }))
            }),
        )
    }
}
