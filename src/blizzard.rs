use crate::{
    mice::Tab,
    ux::{self, DeviceLink, DevicePhotos},
};
use eframe::egui::{self, Color32, Rect, pos2, vec2};
use hidapi::{HidApi, HidDevice};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
    time::Duration,
};

const DRIVER: &str = "Teclado Gamer Blizzard.exe";
const PACKAGE: &str = "https://drive.google.com/file/d/1A0w5csI4S5REeyj2biisYYtz3DLYwyBb/view";
const SEMITEK: (u16, u16) = (0x1ea7, 0x0907);
const XS63_MODEL: u32 = 656802002;
const XS63_FIRMWARE: u32 = 0x94221111;

pub fn present() -> Option<bool> {
    let api = HidApi::new().ok()?;
    let mut candidate = false;
    for device in api.device_list() {
        if device.product_string().is_some_and(|name| {
            let name = name.to_ascii_lowercase();
            name.contains("blizzard") || name.contains("xs63 sn")
        }) {
            return Some(true);
        }
        candidate |= (device.vendor_id(), device.product_id()) == SEMITEK;
    }
    if candidate { None } else { Some(false) }
}

fn crc(data: &[u8]) -> u16 {
    let mut value = 0xffffu16;
    for &byte in data {
        value ^= u16::from(byte) << 8;
        for _ in 0..8 {
            let poly = if value & 0x8000 != 0 { 0x1021 } else { 0 };
            value = (value << 1) ^ poly;
        }
    }
    value
}

fn read_info(hid: &HidDevice, opcode: [u8; 2]) -> Option<[u8; 64]> {
    let mut request = [0u8; 65];
    request[1..3].copy_from_slice(&opcode);
    let code = crc(&request[1..]);
    request[7..9].copy_from_slice(&code.to_le_bytes());
    if hid.write(&request).ok()? != request.len() {
        return None;
    }
    let mut buffer = [0u8; 65];
    let size = hid.read_timeout(&mut buffer, 250).ok()?;
    let mut reply = [0u8; 64];
    match size {
        64 => reply.copy_from_slice(&buffer[..64]),
        65 if buffer[0] == 0 => reply.copy_from_slice(&buffer[1..]),
        _ => return None,
    }
    if reply[..2] != opcode || reply[2] != 1 {
        return None;
    }
    let received = u16::from_le_bytes([reply[6], reply[7]]);
    reply[6..8].fill(0);
    (received == crc(&reply)).then_some(reply)
}

fn identify() -> Result<String, String> {
    let api = HidApi::new().map_err(|error| error.to_string())?;
    for device in api.device_list().filter(|device| {
        (device.vendor_id(), device.product_id()) == SEMITEK && device.usage_page() >= 0xff00
    }) {
        let Ok(hid) = device.open_device(&api) else {
            continue;
        };
        let Some(firmware) = read_info(&hid, [1, 1]) else {
            continue;
        };
        let Some(model) = read_info(&hid, [1, 8]) else {
            continue;
        };
        if crc(&model[8..14]) != u16::from_le_bytes([model[14], model[15]]) {
            continue;
        }
        let firmware_id = u32::from_le_bytes(firmware[8..12].try_into().unwrap());
        let model_id = u32::from_le_bytes(model[8..12].try_into().unwrap());
        return Ok(if (model_id, firmware_id) == (XS63_MODEL, XS63_FIRMWARE) {
            format!("XS63 RGB identificado · modelo {model_id} · firmware {firmware_id:08X}.")
        } else {
            format!("Revisão USB identificada · modelo {model_id} · firmware {firmware_id:08X}.")
        });
    }
    Err("Conecte o Blizzard por USB e feche o configurador oficial antes de verificar.".into())
}

fn driver_setting() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|root| {
        PathBuf::from(root)
            .join("Hub-Blizzard-Kysona")
            .join("blizzard-driver.txt")
    })
}

fn detect_driver() -> Option<PathBuf> {
    if let Some(path) = driver_setting()
        .and_then(|setting| fs::read_to_string(setting).ok())
        .map(PathBuf::from)
        .filter(|path| path.is_file())
    {
        return Some(path);
    }

    let adjacent = std::env::current_exe()
        .ok()?
        .parent()?
        .join("Blizzard")
        .join(DRIVER);
    if adjacent.is_file() {
        return Some(adjacent);
    }
    for root in ["ProgramFiles(x86)", "ProgramFiles"]
        .into_iter()
        .filter_map(std::env::var_os)
    {
        for dir in [
            "Teclado Gamer Blizzard",
            "Husky Gaming/Teclado Gamer Blizzard",
        ] {
            let path = PathBuf::from(&root).join(dir).join(DRIVER);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

pub struct Panel {
    effect: usize,
    sections: usize,
    color: [u8; 3],
    brightness: u8,
    led_mask: Option<egui::TextureHandle>,
    driver: String,
    locate: bool,
    message: String,
    error: bool,
    query: Option<mpsc::Receiver<Result<String, String>>>,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            effect: 0,
            sections: 0,
            color: [255, 108, 143],
            brightness: 68,
            led_mask: None,
            driver: detect_driver()
                .map_or_else(String::new, |path| path.to_string_lossy().into_owned()),
            locate: false,
            message: String::new(),
            error: false,
            query: None,
        }
    }
}

impl Panel {
    pub fn show(&mut self, ui: &mut egui::Ui, photos: &DevicePhotos, link: DeviceLink) {
        if let Some(query) = &self.query {
            match query.try_recv() {
                Ok(result) => {
                    self.error = result.is_err();
                    self.message = result.unwrap_or_else(|error| error);
                    self.query = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.query = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        egui::ScrollArea::vertical().id_salt("blizzard").show(ui, |ui| {
            ux::centered(ui, 1120.0, |ui| {
                ux::panel_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width().max(700.0));
                    ux::page_title(ui, "Husky Blizzard");
                    ui.label(egui::RichText::new("60% mecânico · ABNT2 · branco").color(ux::MUTED));
                    ui.add_space(14.0);
                    let height = (ui.available_width() * 0.30).clamp(180.0, 249.0);
                    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
                    if let Some(rect) = photos.paint(ui.painter(), Tab::Keyboard, area, Color32::WHITE) {
                        if self.sections == 0 && self.effect != 0 {
                            self.paint_rgb(ui, rect);
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label(link.label());
                        if link == DeviceLink::Cable {
                            ui.weak("RGB sem leitura confirmada");
                        }
                        if ui.add_enabled(self.query.is_none(), egui::Button::new("Identificar por USB")).clicked() {
                            let (sender, receiver) = mpsc::channel();
                            let context = ui.ctx().clone();
                            self.query = Some(receiver);
                            std::thread::spawn(move || {
                                let _ = sender.send(identify());
                                context.request_repaint();
                            });
                        }
                        if self.query.is_some() { ui.spinner(); }
                    });
                });
                ui.add_space(12.0);
                ux::panel_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width().max(700.0));
                    ui.horizontal_wrapped(|ui| {
                        for (index, label) in ["Iluminação", "Teclas e macros"].into_iter().enumerate() {
                            if ux::section_button(ui, label, index == self.sections, ux::ACCENT) { self.sections = index; }
                        }
                    });
                    ui.add_space(8.0);
                    if self.sections == 0 {
                        ui.label(egui::RichText::new("Simulação da iluminação").strong());
                        ui.horizontal_wrapped(|ui| {
                            for (index, effect) in ["Desligado", "Cor fixa", "Respiração", "Aurora"].into_iter().enumerate() {
                                if ui.selectable_label(self.effect == index, effect).clicked() { self.effect = index; }
                            }
                            ui.color_edit_button_srgb(&mut self.color);
                            ui.add(egui::Slider::new(&mut self.brightness, 0..=100).suffix("%").text("Brilho"));
                        });
                        ui.colored_label(ux::MUTED, "Use o configurador da Husky para aplicar os efeitos no teclado.");
                    } else {
                        ui.label("Use o configurador da Husky para editar perfis, associações de teclas e macros.");
                    }
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Abrir configurador Husky").clicked() { self.launch(); }
                        if ui.button(if self.locate { "Ocultar caminho" } else { "Localizar executável" }).clicked() { self.locate = !self.locate; }
                        ui.hyperlink_to("Pacote oficial", PACKAGE);
                    });
                    if self.locate {
                        ui.add(egui::TextEdit::singleline(&mut self.driver).desired_width(f32::INFINITY)
                            .hint_text("Caminho de Teclado Gamer Blizzard.exe"));
                    }
                    if !self.message.is_empty() {
                        ui.colored_label(if self.error { Color32::LIGHT_RED } else { ux::ACCENT }, &self.message);
                    }
                });
            });
        });
    }

    fn launch(&mut self) {
        let path = Path::new(self.driver.trim().trim_matches('"'));
        let result = (|| {
            if !path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(DRIVER))
                || !path.is_file()
            {
                self.locate = true;
                return Err("Localize o executável do configurador Husky após instalar ou extrair o pacote.".into());
            }
            let path = path.canonicalize().map_err(|error| error.to_string())?;
            Command::new(&path)
                .current_dir(path.parent().unwrap())
                .spawn()
                .map_err(|error| format!("O configurador não abriu. {error}"))?;
            if let Some(setting) = driver_setting() {
                if fs::create_dir_all(setting.parent().unwrap()).is_ok() {
                    let _ = fs::write(setting, path.to_string_lossy().as_bytes());
                }
            }
            Ok("Configurador Husky aberto.".into())
        })();
        self.error = result.is_err();
        self.message = result.unwrap_or_else(|error| error);
    }

    fn paint_rgb(&mut self, ui: &egui::Ui, photo: Rect) {
        if self.brightness == 0 {
            return;
        }
        let elapsed = ui.input(|input| input.time) as f32;
        let intensity = f32::from(self.brightness) / 100.0;
        if self.effect >= 2 {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
        let pulse = if self.effect == 2 {
            0.28 + 0.72 * (0.5 - 0.5 * (elapsed * 3.2).cos())
        } else {
            1.0
        };
        let mask = self.led_mask.get_or_insert_with(|| {
            let image = image::load_from_memory_with_format(
                include_bytes!("../assets/blizzard-led-mask.png"),
                image::ImageFormat::Png,
            )
            .expect("máscara PNG incorporada")
            .into_rgba8();
            ui.ctx().load_texture(
                "blizzard-led-mask",
                egui::ColorImage::from_rgba_unmultiplied(
                    [image.width() as usize, image.height() as usize],
                    image.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            )
        });
        let [r, g, b] = self.color;
        if self.effect != 3 {
            ui.painter().image(
                mask.id(),
                photo,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::from_rgba_unmultiplied(r, g, b, (intensity * pulse * 236.0) as u8),
            );
            return;
        }
        let mut wave = egui::Mesh::with_texture(mask.id());
        for column in 0..32 {
            let left = column as f32 / 32.0;
            let right = (column + 1) as f32 / 32.0;
            let color = Color32::from(egui::ecolor::Hsva::new(
                (left - elapsed * 0.20).rem_euclid(1.0),
                0.70,
                1.0,
                intensity * 0.9,
            ));
            wave.add_rect_with_uv(
                Rect::from_min_max(
                    pos2(photo.left() + photo.width() * left, photo.top()),
                    pos2(photo.left() + photo.width() * right, photo.bottom()),
                ),
                Rect::from_min_max(pos2(left, 0.0), pos2(right, 1.0)),
                color,
            );
        }
        ui.painter().add(wave);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_the_keyboard_protocol_checksum() {
        assert_eq!(crc(b"123456789"), 0x29b1);
    }

    #[test]
    fn lighting_mask_stays_inside_the_photo() {
        let decode = |bytes| {
            image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
                .unwrap()
                .into_rgba8()
        };
        let photo = decode(include_bytes!("../assets/blizzard-white.png"));
        let light = decode(include_bytes!("../assets/blizzard-led-mask.png"));
        assert_eq!(photo.dimensions(), light.dimensions());
        let count = photo
            .pixels()
            .zip(light.pixels())
            .filter(|(photo, light)| {
                if light[3] == 0 {
                    return false;
                }
                assert!(photo[3] >= 240);
                true
            })
            .count();
        assert!(count > 1000);
    }
}
