use crate::{
    battery::MouseCharge,
    ux::{self, DeviceLink, DevicePhotos},
};
use eframe::egui;
use hidapi::{HidApi, HidDevice};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const KYSONA: u16 = 0x3554;
const DELUX: u16 = 0x258a;
const KYSONA_IDS: [u16; 2] = [0xf57d, 0xf57c];
const DELUX_RECEIVER: u16 = 0x002f;
type Result<T> = std::result::Result<T, String>;

struct DeviceIo(windows_sys::Win32::Foundation::HANDLE);

impl DeviceIo {
    // The configuration UI and the battery process share the same HID channels.
    fn acquire(timeout_ms: u32) -> Result<Option<Self>> {
        use windows_sys::{
            Win32::{
                Foundation::{CloseHandle, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT},
                System::Threading::{CreateMutexW, WaitForSingleObject},
            },
            core::w,
        };
        unsafe {
            let handle = CreateMutexW(std::ptr::null(), 0, w!("Local\\MAD68-Rust-MouseIo"));
            if handle.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let wait = WaitForSingleObject(handle, timeout_ms);
            if matches!(wait, WAIT_OBJECT_0 | WAIT_ABANDONED) {
                return Ok(Some(Self(handle)));
            }
            let error = std::io::Error::last_os_error();
            CloseHandle(handle);
            if wait == WAIT_TIMEOUT {
                Ok(None)
            } else {
                Err(error.to_string())
            }
        }
    }
}

impl Drop for DeviceIo {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::System::Threading::ReleaseMutex(self.0);
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

// Compx commands documented by OpenKysona and verified on the original F57C.
struct Kysona(HidDevice);

impl Kysona {
    fn connect(api: &HidApi) -> Result<(Self, bool)> {
        for pid in KYSONA_IDS {
            if let Some(info) = api.device_list().find(|info| {
                info.vendor_id() == KYSONA
                    && info.product_id() == pid
                    && info.usage_page() == 0xff02
                    && info.usage() == 2
            }) {
                let mouse = Self(info.open_device(api).map_err(|e| e.to_string())?);
                mouse.request(2, 0, 1, &[1])?;
                let wired = pid == KYSONA_IDS[0];
                if !wired && mouse.request(3, 0, 1, &[1])?[0] == 0 {
                    return Err(
                        "Receptor conectado. Ligue ou mova o Kysona e tente de novo.".into(),
                    );
                }
                return Ok((mouse, wired));
            }
        }
        Err("Conecte o Kysona pelo receptor 2,4 GHz ou pelo cabo USB.".into())
    }

    fn request(&self, command: u8, address: u16, len: u8, payload: &[u8]) -> Result<[u8; 10]> {
        let [high, low] = address.to_be_bytes();
        let mut packet = [0u8; 17];
        packet[..6].copy_from_slice(&[8, command, 0, high, low, len]);
        packet[6..6 + payload.len()].copy_from_slice(payload);
        packet[16] = checksum(&packet[..16]);
        self.0.write(&packet).map_err(|e| e.to_string())?;
        let deadline = Instant::now() + Duration::from_millis(650);
        let mut reply = [0; 128];
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            let size = self
                .0
                .read_timeout(&mut reply, remaining.as_millis().max(1) as i32)
                .map_err(|e| e.to_string())?;
            if size == 0 {
                break;
            }
            if size < 17
                || reply[0] != 8
                || reply[1] != command
                || (matches!(command, 7 | 8) && reply[3..5] != [high, low])
            {
                continue;
            }
            if reply[16] != checksum(&reply[..16]) {
                return Err(format!("Resposta inválida do Kysona ({command:#04x})."));
            }
            return Ok(reply[6..16].try_into().unwrap());
        }
        Err(format!(
            "O Kysona não respondeu ({command:#04x}). Mova o mouse para acordá-lo."
        ))
    }

    fn read_record(&self, address: u16, length: usize) -> Result<Vec<u8>> {
        let mut result = self.request(8, address, length as u8, &[]);
        if result.is_err() {
            self.request(2, 0, 1, &[1])?;
            result = self.request(8, address, length as u8, &[]);
        }
        Ok(result?[..length].to_vec())
    }

    fn read(&self) -> Result<[u8; 192]> {
        let mut block = [0; 192];
        for (index, chunk) in block.chunks_mut(10).enumerate() {
            chunk.copy_from_slice(&self.read_record((10 * index) as u16, chunk.len())?);
        }
        if ![0, 2, 4]
            .into_iter()
            .all(|i| checksum(&block[i..i + 1]) == block[i + 1])
            || ![1, 2, 4, 8].contains(&block[0])
            || !(1..=8).contains(&block[2])
            || block[4] >= block[2]
        {
            return Err("O Kysona retornou um perfil que o hub ainda não reconhece.".into());
        }
        Ok(block)
    }

    fn apply(&self, changes: &[Change]) -> Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let profile = self.request(0x0e, 0, 0, &[])?[0];
        if profile > 1 {
            return Err("Perfil do Kysona desconhecido.".into());
        }
        for change in changes {
            if self.read_record(change.address, change.old.len())? != change.old {
                return Err("O perfil do Kysona mudou. Releia o mouse antes de aplicar.".into());
            }
        }
        let mut attempted = Vec::new();
        let applied: Result<()> = (|| {
            for change in changes {
                attempted.push(change);
                self.write_record(change.address, &change.new)?;
            }
            self.request(0x0f, 0, 1, &[profile])?;
            Ok(())
        })();
        if let Err(error) = applied {
            let mut restored = true;
            for change in attempted.into_iter().rev() {
                restored &= self.write_record(change.address, &change.old).is_ok();
            }
            restored &= self.request(0x0f, 0, 1, &[profile]).is_ok();
            return Err(format!(
                "{error} {}",
                if restored {
                    "A configuração anterior foi restaurada."
                } else {
                    "Releia para conferir a configuração gravada."
                }
            ));
        }
        Ok(())
    }

    fn write_record(&self, address: u16, bytes: &[u8]) -> Result<()> {
        self.request(7, address, bytes.len() as u8, bytes)?;
        std::thread::sleep(Duration::from_millis(18));
        if self.read_record(address, bytes.len())? != bytes {
            return Err(format!("O Kysona recusou o ajuste em {address:#04x}."));
        }
        Ok(())
    }
}

fn checksum(bytes: &[u8]) -> u8 {
    bytes
        .iter()
        .fold(0x55u8, |acc, byte| acc.wrapping_sub(*byte))
}

// IDs are shared by SinoWealth receivers. Validate the HID layout, firmware
// and config page before enabling configuration changes.
struct Delux {
    command: HidDevice,
    config: HidDevice,
    wired: bool,
}

impl Delux {
    fn connect(api: &HidApi) -> Result<Self> {
        for pid in [0x002e, DELUX_RECEIVER] {
            let open = |report, desc_needle: &[u8]| -> Option<HidDevice> {
                api.device_list()
                    .filter(|i| {
                        i.vendor_id() == DELUX
                            && i.product_id() == pid
                            && i.interface_number() == 1
                            && i.usage_page() == 0xff00
                    })
                    .find_map(|info| {
                        let hid = info.open_device(api).ok()?;
                        let mut desc = [0; 4096];
                        let n = hid.get_report_descriptor(&mut desc).ok()?;
                        (desc[..n].windows(2).any(|w| w == [0x85, report])
                            && desc[..n]
                                .windows(desc_needle.len())
                                .any(|w| w == desc_needle))
                        .then_some(hid)
                    })
            };
            if let (Some(command), Some(config)) =
                (open(5, &[0x95, 7, 0xb1]), open(8, &[0x96, 7, 2, 0xb1]))
            {
                let dev = Self {
                    command,
                    config,
                    wired: pid == 0x002e,
                };
                let version = dev.query(1)?;
                if &version[2..6] != b"2800" {
                    return Err(format!(
                        "Variante do Delux ainda não validada ({:02x?}).",
                        &version[2..6]
                    ));
                }
                if !dev.wired && dev.query(0x80)?[2] != 1 {
                    return Err("Receptor conectado. Ligue ou mova o Delux e tente de novo.".into());
                }
                return Ok(dev);
            }
        }
        Err("Conecte o Delux M800 pelo receptor 2,4 GHz ou pelo cabo USB.".into())
    }

    fn send(&self, cmd: u8) -> Result<()> {
        self.command
            .send_feature_report(&[5, cmd, 0, 0, 0, 0, 0, 0])
            .map_err(|e| e.to_string())
    }

    fn query(&self, cmd: u8) -> Result<[u8; 8]> {
        self.send(cmd)?;
        if cmd == 0x90 {
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut reply = [0; 8];
        reply[0] = 5;
        let n = self
            .command
            .get_feature_report(&mut reply)
            .map_err(|e| e.to_string())?;
        if n < 6 || reply[0..2] != [5, cmd] {
            return Err(format!(
                "Resposta inválida do Delux ({cmd:#04x}): {reply:02x?}."
            ));
        }
        Ok(reply)
    }

    fn charge(&self) -> Result<crate::battery::Charge> {
        Ok(delux_charge(self.query(0x90)?, self.wired))
    }

    fn page(&self, offset: u8) -> u8 {
        if self.wired {
            0x11 + offset
        } else {
            0x21 + offset
        }
    }

    fn read(&self) -> Result<[u8; 520]> {
        self.read_page(0, 154)
    }

    fn read_page(&self, offset: u8, size: usize) -> Result<[u8; 520]> {
        let page = self.page(offset);
        self.send(page)?;
        if !self.wired {
            std::thread::sleep(Duration::from_millis(35));
        }
        let mut config = [0; 520];
        config[0] = 8;
        let n = self
            .config
            .get_feature_report(&mut config)
            .map_err(|e| e.to_string())?;
        if n != size
            || config[..2] != [8, page]
            || (offset == 0 && !(1..=8).contains(&(config[11] & 15)))
        {
            return Err(format!(
                "Configuração do Delux não reconhecida ({n} bytes, {:02x?}).",
                &config[..12]
            ));
        }
        Ok(config)
    }

    fn apply(&self, before: &[u8; 520], after: &[u8; 520]) -> Result<()> {
        let current = self.read()?;
        if current[8..154] != before[8..154] {
            return Err("O perfil do Delux mudou. Releia o mouse antes de aplicar.".into());
        }
        if before == after {
            return Ok(());
        }
        let applied = self
            .write_config(after)
            .and_then(|_| self.read())
            .and_then(|readback| {
                let matches = [10..12, 13..29, 45..70, 72..76].into_iter().all(|range| {
                    range
                        .into_iter()
                        .all(|i| before[i] == after[i] || readback[i] == after[i])
                });
                if matches {
                    Ok(())
                } else {
                    Err("O Delux recusou parte dos ajustes.".into())
                }
            });
        if let Err(error) = applied {
            let restored = self
                .read()
                .and_then(|current| {
                    if current[8..154] != before[8..154] {
                        self.write_config(before)?;
                    }
                    self.read()
                })
                .is_ok_and(|readback| readback[8..154] == before[8..154]);
            return Err(format!(
                "{error} {}",
                if restored {
                    "A configuração anterior foi confirmada."
                } else {
                    "Releia para conferir a configuração gravada."
                }
            ));
        }
        Ok(())
    }

    fn write_config(&self, value: &[u8; 520]) -> Result<()> {
        let mut packet = *value;
        packet[3] = 146;
        self.config
            .send_feature_report(&packet)
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(80));
        self.query(0x90).map(|_| ())
    }

    fn button_map(&self) -> Option<DeluxButtons> {
        let page = self.read_page(1, 88).ok()?;
        let mut map = [[0; 4]; 20];
        for (slot, bytes) in map.iter_mut().zip(page[8..88].chunks_exact(4)) {
            slot.copy_from_slice(bytes);
        }
        map.iter()
            .any(|record| record[0] != 0)
            .then_some(DeluxButtons(map))
    }

    fn write_buttons(&self, buttons: &DeluxButtons) -> Result<()> {
        if !buttons.has_left_click() {
            return Err("Mantenha pelo menos um botão com clique esquerdo.".into());
        }
        if !self.wired && self.query(0x80)?[2] != 1 {
            return Err("O Delux está fora do alcance do receptor.".into());
        }
        let mut report = [0; 520];
        report[..4].copy_from_slice(&[8, self.page(1), 0, 80]);
        for (bytes, slot) in report[8..88].chunks_exact_mut(4).zip(buttons.0) {
            bytes.copy_from_slice(&slot);
        }
        self.config
            .send_feature_report(&report)
            .map_err(|err| err.to_string())?;
        std::thread::sleep(Duration::from_millis(80));
        self.query(0x90)?;
        if let Some(readback) = self.button_map() {
            if readback != *buttons {
                return Err("O mapa lido do Delux diverge do mapa enviado.".into());
            }
        }
        Ok(())
    }
}

fn delux_charge(reply: [u8; 8], wired: bool) -> crate::battery::Charge {
    use crate::battery::Charge;
    // The vendor M800DB app uses 0x90 for charge status. The receiver
    // returns 0x11 + battery level; 0x10 is the wired status format.
    match reply {
        [5, 0x90, 0x11, level @ 0..=100, ..] => Charge::Level {
            level,
            charging: false,
        },
        [5, 0x90, 0x10, _, ..] if wired => Charge::Usb,
        _ => Charge::Unavailable,
    }
}

#[cfg(test)]
#[test]
fn reads_delux_battery_without_treating_wired_status_as_percentage() {
    use crate::battery::Charge;
    assert_eq!(
        delux_charge([5, 0x90, 0x11, 0x50, 0, 0, 0, 0], false),
        Charge::Level {
            level: 80,
            charging: false
        }
    );
    assert_eq!(
        delux_charge([5, 0x90, 0x10, 1, 0, 0, 0, 0], true),
        Charge::Usb
    );
    assert_eq!(
        delux_charge([5, 0x90, 0x10, 1, 0, 0, 0, 0], false),
        Charge::Unavailable
    );
    assert_eq!(
        delux_charge([5, 0x90, 0x11, 255, 0, 0, 0, 0], false),
        Charge::Unavailable
    );
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
struct DeluxButtons([[u8; 4]; 20]);

impl DeluxButtons {
    fn factory() -> Self {
        let mut slots = [[0x50, 1, 0, 0]; 20];
        for (slot, mask) in slots.iter_mut().zip([1, 2, 4, 8, 16]) {
            *slot = [0x11, mask, 0, 0];
        }
        slots[5] = [0x41, 0, 0, 0];
        Self(slots)
    }

    fn has_left_click(&self) -> bool {
        self.0[..6]
            .iter()
            .any(|slot| slot[0] == 0x11 && slot[1] & 1 != 0)
    }

    fn cache_path(wired: bool) -> std::io::Result<std::path::PathBuf> {
        Ok(std::env::current_exe()?.with_file_name(if wired {
            "Delux-M800-botoes-cabo.json"
        } else {
            "Delux-M800-botoes-receptor.json"
        }))
    }

    fn cached(wired: bool) -> Option<Self> {
        let bytes = std::fs::read(Self::cache_path(wired).ok()?).ok()?;
        let map: Self = serde_json::from_slice(&bytes).ok()?;
        map.has_left_click().then_some(map)
    }

    fn cache(&self, wired: bool) -> Result<()> {
        let path = Self::cache_path(wired).map_err(|err| err.to_string())?;
        let temporary = path.with_extension("tmp");
        let bytes = serde_json::to_vec_pretty(self).map_err(|err| err.to_string())?;
        std::fs::write(&temporary, bytes)
            .and_then(|_| std::fs::rename(temporary, path))
            .map_err(|err| format!("Mapa enviado ao Delux. Falha ao salvar a cópia local ({err})."))
    }
}

pub fn probe() -> Result<()> {
    let _io = DeviceIo::acquire(4_000)?.ok_or("O mouse está ocupado. Tente novamente.")?;
    let api = HidApi::new().map_err(|e| e.to_string())?;
    for info in api.device_list().filter(|info| {
        (info.vendor_id() == KYSONA && KYSONA_IDS.contains(&info.product_id()))
            || (info.vendor_id() == DELUX && [0x002e, DELUX_RECEIVER].contains(&info.product_id()))
    }) {
        println!(
            "{:04x}:{:04x} mi={} usage={:04x}:{:04x} {:?}",
            info.vendor_id(),
            info.product_id(),
            info.interface_number(),
            info.usage_page(),
            info.usage(),
            info.product_string()
        );
        if info.usage_page() >= 0xff00 {
            let mut desc = [0; 4096];
            let result = info
                .open_device(&api)
                .and_then(|h| h.get_report_descriptor(&mut desc));
            if let Ok(n) = result {
                println!("  {:02x?}", &desc[..n]);
            }
        }
    }
    println!(
        "Delux: {:02x?}",
        Delux::connect(&api)
            .and_then(|dev| dev.read())
            .map(|data| data[..154].to_vec())
    );
    println!(
        "Botões Delux: {:02x?}",
        Delux::connect(&api)
            .and_then(|dev| dev.read_page(1, 88))
            .map(|data| data[..36].to_vec())
    );
    let (mouse, wired) = Kysona::connect(&api)?;
    println!(
        "Kysona USB: {wired}; ligado: {:?}",
        mouse.request(3, 0, 1, &[1])
    );
    println!("Bateria: {:?}", mouse.request(4, 0, 0, &[]));
    println!("Perfil: {:?}", mouse.request(0x0e, 0, 0, &[]));
    println!("Configuração: {:02x?}", mouse.read());
    Ok(())
}

pub fn verify(name: &str) -> Result<()> {
    let _io = DeviceIo::acquire(4_000)?.ok_or("O mouse está ocupado. Tente novamente.")?;
    let api = HidApi::new().map_err(|e| e.to_string())?;
    match name {
        "delux" => {
            let device = Delux::connect(&api)?;
            let before = device.read()?;
            let mut after = before;
            let address = 13 + 2 * usize::from((before[11] >> 4).saturating_sub(1));
            let temporary = if before[address..address + 2] == [16, 0] {
                15
            } else {
                16
            };
            after[address..address + 2].copy_from_slice(&[temporary, 0]);
            after[72] = before[72].abs_diff(32);
            let changed = device.apply(&before, &after);
            let current = device.read()?;
            if current[8..154] != before[8..154] {
                device.apply(&current, &before)?;
            }
            if device.read()?[8..154] != before[8..154] {
                return Err("Restauração do Delux não confirmada.".into());
            }
            changed?;
            println!("Delux: DPI e brilho gravados, confirmados e restaurados.");
        }
        "kysona" => {
            let (device, _) = Kysona::connect(&api)?;
            let before = device.read()?;
            let mut after = before;
            let address = 0x0c + 4 * usize::from(before[4]);
            let value = if before[address..address + 3] == [16, 16, 0] {
                15
            } else {
                16
            };
            put(&mut after, address, &[value, value, 0]);
            let changed = device.apply(&kysona_changes(&before, &after));
            let current = device.read()?;
            device.apply(&kysona_changes(&current, &before))?;
            if device.read()?[address..address + 4] != before[address..address + 4] {
                return Err("Restauração do Kysona não confirmada.".into());
            }
            changed?;
            println!("Kysona: DPI gravado, confirmado e restaurado.");
        }
        _ => return Err("Informe kysona ou delux.".into()),
    }
    Ok(())
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Overview,
    Keyboard,
    Kysona,
    Delux,
}

impl Tab {
    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "Visão geral",
            Self::Keyboard => "Husky Blizzard",
            Self::Kysona => "Kysona M600",
            Self::Delux => "Delux M800",
        }
    }
}

struct Change {
    address: u16,
    old: Vec<u8>,
    new: Vec<u8>,
}

#[derive(Clone)]
enum Settings {
    Kysona([u8; 192]),
    Delux(Box<DeluxSettings>),
}

#[derive(Clone)]
struct DeluxSettings {
    config: [u8; 520],
    buttons: Option<DeluxButtons>,
    buttons_read: bool,
}

struct Snapshot {
    wired: bool,
    settings: Settings,
    notice: Option<String>,
}

fn read(tab: Tab, previous: Option<(Snapshot, Settings)>) -> Result<Snapshot> {
    let _io = DeviceIo::acquire(4_000)?.ok_or("O mouse está ocupado. Tente novamente.")?;
    let api = HidApi::new().map_err(|e| e.to_string())?;
    match tab {
        Tab::Kysona => {
            let (device, wired) = Kysona::connect(&api)?;
            if let Some((snapshot, Settings::Kysona(after))) = previous {
                if snapshot.wired != wired {
                    return Err("A conexão mudou. Aguarde a nova leitura.".into());
                }
                if let Settings::Kysona(before) = snapshot.settings {
                    device.apply(&kysona_changes(&before, &after))?;
                }
            }
            Ok(Snapshot {
                wired,
                settings: Settings::Kysona(device.read()?),
                notice: None,
            })
        }
        Tab::Delux => {
            let device = Delux::connect(&api)?;
            let mut config = device.read()?;
            let mut sent_buttons = None;
            let mut notice = None;
            let mut buttons = device.button_map();
            if let Some((snapshot, Settings::Delux(after))) = previous {
                if snapshot.wired != device.wired {
                    return Err("A conexão mudou. Aguarde a nova leitura.".into());
                }
                if let Settings::Delux(before) = snapshot.settings {
                    let pending_map = if before.buttons != after.buttons {
                        let map = after
                            .buttons
                            .as_ref()
                            .ok_or("Selecione um mapa de botões.")?;
                        if buttons.is_some() && before.buttons != buttons {
                            return Err(
                                "O mapa de botões mudou. Releia o Delux antes de gravar.".into()
                            );
                        }
                        Some(map)
                    } else {
                        None
                    };
                    let config_changed = before.config != after.config;
                    if config_changed {
                        device.apply(&before.config, &after.config)?;
                        config = device.read()?;
                    }
                    if let Some(map) = pending_map {
                        if let Err(error) = device.write_buttons(map) {
                            if config_changed && device.apply(&config, &before.config).is_err() {
                                return Err(format!(
                                    "{error} Releia o Delux para conferir os outros ajustes."
                                ));
                            }
                            return Err(error);
                        }
                        buttons = device.button_map();
                        notice = Some(match map.cache(device.wired) {
                            Err(error) => error,
                            Ok(()) if buttons.is_some() => {
                                "Mapa de botões confirmado no Delux.".into()
                            }
                            Ok(()) => {
                                "Mapa de botões enviado ao Delux. A cópia local foi salva.".into()
                            }
                        });
                        sent_buttons = Some(map.clone());
                    }
                }
            }
            let buttons_read = buttons.is_some();
            Ok(Snapshot {
                wired: device.wired,
                settings: Settings::Delux(Box::new(DeluxSettings {
                    config,
                    buttons: buttons
                        .or(sent_buttons)
                        .or_else(|| DeluxButtons::cached(device.wired)),
                    buttons_read,
                })),
                notice,
            })
        }
        Tab::Overview | Tab::Keyboard => unreachable!(),
    }
}

pub fn connections() -> Option<[Option<bool>; 2]> {
    let api = HidApi::new().ok()?;
    let link = |vendor, pids: [u16; 2]| {
        pids.into_iter().enumerate().find_map(|(index, product)| {
            api.device_list()
                .any(|device| device.vendor_id() == vendor && device.product_id() == product)
                .then_some(index == 0)
        })
    };
    Some([link(KYSONA, KYSONA_IDS), None])
}

pub fn batteries() -> Option<Vec<crate::battery::Reading>> {
    use crate::battery::{Charge, Reading};
    let _io = DeviceIo::acquire(0).ok()??;
    let api = HidApi::new().ok()?;
    let has = |vid, pids: &[u16]| {
        api.device_list()
            .any(|d| d.vendor_id() == vid && pids.contains(&d.product_id()))
    };
    let mut readings = Vec::new();
    if has(KYSONA, &KYSONA_IDS) {
        let mut wired = has(KYSONA, &[KYSONA_IDS[0]]);
        let charge = Kysona::connect(&api)
            .and_then(|(mouse, via_cable)| {
                wired = via_cable;
                mouse.request(4, 0, 0, &[])
            })
            .ok()
            .filter(|reply| reply[0] <= 100)
            .map_or(Charge::Unavailable, |reply| Charge::Level {
                level: reply[0],
                charging: reply[1] != 0,
            });
        readings.push(Reading::mouse("kysona-m600", "Kysona M600", wired, charge));
    }
    Some(readings)
}

fn kysona_changes(before: &[u8; 192], after: &[u8; 192]) -> Vec<Change> {
    let stage_fields = if after[2] < before[2] { [4, 2] } else { [2, 4] };
    [0, 0x0a, 0xa9, 0xab, 0xaf, 0xb1, 0xb5, 0xb9]
        .into_iter()
        .map(|i| (i, 2))
        .chain((0x0c..0x4c).step_by(4).map(|i| (i, 4)))
        .chain((0x60..0x78).step_by(4).map(|i| (i, 4)))
        .chain(stage_fields.into_iter().map(|i| (i, 2)))
        .filter_map(|(i, n)| {
            let old = &before[i..i + n];
            let new = &after[i..i + n];
            (old != new).then(|| Change {
                address: i as u16,
                old: old.to_vec(),
                new: new.to_vec(),
            })
        })
        .collect()
}

#[derive(Default)]
pub struct Panel {
    section: MouseSection,
    selected_button: usize,
    snapshot: Option<Snapshot>,
    draft: Option<Settings>,
    job: Option<mpsc::Receiver<Result<Snapshot>>>,
    status: String,
    status_until: Option<Instant>,
    failed: bool,
    applying: bool,
    link: Option<DeviceLink>,
    job_link: Option<DeviceLink>,
    read_pending: bool,
    next_read: Option<Instant>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum MouseSection {
    #[default]
    Sensitivity,
    Buttons,
    Sensor,
    Lighting,
}

impl MouseSection {
    fn label(self) -> &'static str {
        match self {
            Self::Sensitivity => "Sensibilidade",
            Self::Buttons => "Botões",
            Self::Sensor => "Sensor e clique",
            Self::Lighting => "Iluminação",
        }
    }
}

impl Panel {
    pub fn awake(&mut self) {
        if self.snapshot.is_none() {
            self.read_pending = true;
        }
    }

    pub fn poll(&mut self, tab: Tab, context: &egui::Context, link: DeviceLink, active: bool) {
        if self.link != Some(link) {
            self.link = Some(link);
            self.read_pending = true;
            self.next_read = None;
            if !self.changes().0 && !self.applying {
                self.snapshot = None;
                self.draft = None;
                self.failed = false;
                self.status.clear();
            }
        }
        if let Some(job) = &self.job {
            let result = match job.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("A leitura do mouse foi interrompida.".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.job = None;
                let applied = std::mem::take(&mut self.applying);
                if self.job_link == self.link {
                    match result {
                        Ok(mut snapshot) => {
                            self.draft = Some(snapshot.settings.clone());
                            self.failed = false;
                            self.status = snapshot.notice.take().unwrap_or_else(|| {
                                if applied {
                                    "Ajustes confirmados no mouse."
                                } else {
                                    "Perfil lido do mouse."
                                }
                                .into()
                            });
                            self.snapshot = Some(snapshot);
                            self.status_until = Some(Instant::now() + Duration::from_secs(5));
                            context.request_repaint_after(Duration::from_secs(5));
                        }
                        Err(error) => {
                            self.snapshot = None;
                            self.draft = None;
                            self.failed = true;
                            self.status = error;
                            self.next_read = Some(Instant::now() + Duration::from_secs(5));
                        }
                    }
                }
            }
        }

        let detected = matches!(link, DeviceLink::Cable | DeviceLink::Wireless);
        let can_read = detected || active && link == DeviceLink::Checking;
        if self.job.is_none()
            && can_read
            && !self.changes().0
            && (self.read_pending || active && self.snapshot.is_none())
        {
            if let Some(delay) = self
                .next_read
                .and_then(|next| next.checked_duration_since(Instant::now()))
            {
                context.request_repaint_after(delay);
            } else {
                self.read_pending = false;
                self.start(tab, context, None);
            }
        }
    }

    fn changes(&self) -> (bool, bool) {
        match (&self.snapshot, &self.draft) {
            (Some(snapshot), Some(draft)) => match (&snapshot.settings, draft) {
                (Settings::Kysona(a), Settings::Kysona(b)) => (
                    a != b,
                    a[0x60..0x78] == b[0x60..0x78]
                        || b[0x60..0x78]
                            .chunks_exact(4)
                            .any(|record| record[..3] == [1, 1, 0]),
                ),
                (Settings::Delux(a), Settings::Delux(b)) => (
                    a.config != b.config || a.buttons != b.buttons,
                    a.buttons == b.buttons
                        || b.buttons.as_ref().is_some_and(DeluxButtons::has_left_click),
                ),
                _ => (false, false),
            },
            _ => (false, false),
        }
    }

    fn pending_sections(&self) -> Vec<&'static str> {
        let mut sections = Vec::new();
        match (&self.snapshot, &self.draft) {
            (
                Some(Snapshot {
                    settings: Settings::Kysona(saved),
                    ..
                }),
                Some(Settings::Kysona(draft)),
            ) => {
                if saved[..6] != draft[..6] || saved[0x0c..0x4c] != draft[0x0c..0x4c] {
                    sections.push("Sensibilidade");
                }
                if saved[0x60..0x78] != draft[0x60..0x78] {
                    sections.push("Botões");
                }
                if saved[6..0x0c] != draft[6..0x0c]
                    || saved[0x4c..0x60] != draft[0x4c..0x60]
                    || saved[0x78..] != draft[0x78..]
                {
                    sections.push("Sensor e clique");
                }
            }
            (
                Some(Snapshot {
                    settings: Settings::Delux(saved),
                    ..
                }),
                Some(Settings::Delux(draft)),
            ) => {
                if saved.config[..69] != draft.config[..69] {
                    sections.push("Sensibilidade");
                }
                if saved.buttons != draft.buttons {
                    sections.push("Botões");
                }
                if saved.config[69..] != draft.config[69..] {
                    sections.push("Iluminação");
                }
            }
            _ => (),
        }
        sections
    }

    fn start(&mut self, tab: Tab, context: &egui::Context, previous: Option<(Snapshot, Settings)>) {
        let (sender, receiver) = mpsc::channel();
        let context = context.clone();
        self.applying = previous.is_some();
        self.job_link = self.link;
        self.job = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(read(tab, previous));
            context.request_repaint();
        });
    }

    pub fn show(
        &mut self,
        tab: Tab,
        ui: &mut egui::Ui,
        photos: &DevicePhotos,
        link: DeviceLink,
        charge: Option<MouseCharge>,
    ) {
        let accent = ux::device_accent(tab);
        let (changed, can_apply) = self.changes();
        let pending = self.pending_sections();
        let mut apply = false;
        let mut discard = false;
        ux::centered(ui, 1100.0, |ui| {
            if changed {
                egui::TopBottomPanel::bottom(egui::Id::new(("mouse-actions", tab.label())))
                    .frame(ux::panel_frame())
                    .show_inside(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.colored_label(
                                accent,
                                format!("Alterações pendentes · {}", pending.join(", ")),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    apply = ui
                                        .add_enabled(
                                            can_apply
                                                && self.job.is_none()
                                                && match (&self.snapshot, link) {
                                                    (Some(snapshot), DeviceLink::Cable) => {
                                                        snapshot.wired
                                                    }
                                                    (Some(snapshot), DeviceLink::Wireless) => {
                                                        !snapshot.wired
                                                    }
                                                    _ => false,
                                                },
                                            egui::Button::new("Aplicar ao mouse")
                                                .fill(ux::selected_fill(accent)),
                                        )
                                        .clicked();
                                    discard = ui
                                        .add_enabled(
                                            self.job.is_none(),
                                            egui::Button::new("Descartar"),
                                        )
                                        .clicked();
                                },
                            );
                        });
                    });
            }
            egui::ScrollArea::vertical().id_salt(("mouse-editor", tab.label())).show(ui, |ui| {
                ui.add_space(10.0);
                ui.horizontal_top(|ui| {
                    let gap = 16.0;
                    ui.spacing_mut().item_spacing.x = gap;
                    let width = ui.available_width();
                    let portrait_width = (width * 0.31).clamp(220.0, 310.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(portrait_width, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ux::panel_frame().show(ui, |ui| {
                                ui.set_width(portrait_width - 38.0);
                                ux::page_title(ui, tab.label());
                                ux::mouse_portrait(
                                    ui, photos, tab, link,
                                    (self.section == MouseSection::Buttons).then_some(&mut self.selected_button),
                                );
                                ux::device_details(ui, tab, link, charge);
                            });
                        },
                    );
                    let editor_width = width - portrait_width - gap;
                    ui.allocate_ui_with_layout(
                        egui::vec2(editor_width, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(editor_width);
                            ui.horizontal_wrapped(|ui| {
                                let third = if tab == Tab::Kysona { MouseSection::Sensor } else { MouseSection::Lighting };
                                for section in [MouseSection::Sensitivity, MouseSection::Buttons, third] {
                                    if ux::section_button(ui, section.label(), self.section == section, accent) {
                                        self.section = section;
                                    }
                                }
                            });
                            ui.add_space(5.0);
                            ux::panel_frame().show(ui, |ui| {
                                ui.set_width(editor_width - 38.0);
                                ui.add_enabled_ui(self.job.is_none(), |ui| {
                                    if self.job.is_some() {
                                        ui.horizontal(|ui| {
                                            ui.spinner();
                                            ui.label(if self.applying { "Aplicando ajustes…" } else { "Lendo o mouse…" });
                                        });
                                    } else if self.failed || self.status_until.is_some_and(|until| until > Instant::now()) {
                                        ui.colored_label(if self.failed { egui::Color32::LIGHT_RED } else { accent }, &self.status);
                                    }
                                    match (&self.snapshot, &mut self.draft, self.section) {
                                        (_, Some(Settings::Kysona(data)), MouseSection::Sensitivity) => kysona_ui(data, ui),
                                        (_, Some(Settings::Kysona(data)), MouseSection::Sensor) => {
                                            ux::section_title(ui, "Sensor e clique");
                                            kysona_sensor_ui(data, ui);
                                        }
                                        (_, Some(Settings::Kysona(data)), MouseSection::Buttons) => {
                                            ux::section_title(ui, "Remapeamento");
                                            ux::button_picker(ui, &mut self.selected_button);
                                            kysona_buttons_ui(data, self.selected_button, ui);
                                        }
                                        (_, Some(Settings::Delux(data)), MouseSection::Sensitivity) => delux_ui(&mut data.config, ui),
                                        (_, Some(Settings::Delux(data)), MouseSection::Lighting) => {
                                            ux::section_title(ui, "Iluminação");
                                            delux_lighting_ui(&mut data.config, ui);
                                        }
                                        (Some(snapshot), Some(Settings::Delux(data)), MouseSection::Buttons) => {
                                            ux::section_title(ui, "Remapeamento");
                                            let has_reference = matches!(&snapshot.settings, Settings::Delux(original) if original.buttons.is_some());
                                            ux::button_picker(ui, &mut self.selected_button);
                                            delux_buttons_ui(data, has_reference, self.selected_button, ui);
                                        }
                                        (_, None, _) if self.job.is_none() && !self.failed => {
                                            ui.label(if link == DeviceLink::Disconnected { "Conecte o mouse para abrir os ajustes." } else { "Aguardando a leitura do mouse…" });
                                        }
                                        _ => (),
                                    }
                                });
                            });
                        },
                    );
                });
                ui.add_space(16.0);
            });
        });
        if let (Some(snapshot), Some(draft)) = (&self.snapshot, &self.draft) {
            if apply {
                let previous = Snapshot {
                    wired: snapshot.wired,
                    settings: snapshot.settings.clone(),
                    notice: None,
                };
                self.start(tab, ui.ctx(), Some((previous, draft.clone())));
            } else if discard {
                self.draft = Some(snapshot.settings.clone());
                self.status = "Alterações descartadas.".into();
                self.status_until = Some(Instant::now() + Duration::from_secs(4));
                ui.ctx().request_repaint();
                ui.ctx().request_repaint_after(Duration::from_secs(4));
            }
        }
    }
}

fn pick(ui: &mut egui::Ui, label: &str, value: &mut u8, choices: &[(u8, &str)]) -> bool {
    let original = *value;
    let current = choices
        .iter()
        .find(|(n, _)| n == value)
        .map_or("Personalizado", |(_, name)| *name);
    ui.horizontal(|ui| {
        ui.label(label);
        egui::ComboBox::from_id_salt(label)
            .selected_text(current)
            .show_ui(ui, |ui| {
                for &(id, name) in choices {
                    ui.selectable_value(value, id, name);
                }
            });
    });
    *value != original
}

fn active_dpi(ui: &mut egui::Ui, dpi: u16, accent: egui::Color32) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(dpi.to_string())
                .size(44.0)
                .strong()
                .color(accent),
        );
        ui.colored_label(ux::MUTED, "DPI ativo");
    });
    ui.add_space(6.0);
}

fn stage_controls(ui: &mut egui::Ui, count: &mut u8, active: &mut u8) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Estágios de DPI");
        if ui.add(egui::DragValue::new(count).range(1..=8)).changed() {
            *active = (*active).min(*count);
        }
    });
    ui.add_space(5.0);
}

fn dpi_stage(
    ui: &mut egui::Ui,
    stage: u8,
    active: &mut u8,
    accent: egui::Color32,
    color: [u8; 3],
    edit: impl FnOnce(&mut egui::Ui),
) {
    let selected = *active == stage;
    ui.push_id(stage, |ui| {
        ux::panel_frame()
            .fill(if selected {
                ux::selected_fill(accent)
            } else {
                ux::SIDEBAR
            })
            .stroke(egui::Stroke::new(
                1.0_f32,
                if selected { accent } else { ux::BORDER },
            ))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_min_width(138.0);
                let title = if selected {
                    format!("Estágio {stage} · ativo")
                } else {
                    format!("Estágio {stage}")
                };
                if ux::section_button(ui, &title, selected, accent) {
                    *active = stage;
                }
                ui.horizontal(|ui| {
                    let (dot, _) =
                        ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().circle_filled(
                        dot.center(),
                        4.0,
                        egui::Color32::from_rgb(color[0], color[1], color[2]),
                    );
                    edit(ui);
                });
            });
    });
}

fn put(data: &mut [u8], address: usize, bytes: &[u8]) {
    data[address..address + bytes.len()].copy_from_slice(bytes);
    data[address + bytes.len()] = checksum(bytes);
}

fn kysona_dpi_step(data: &[u8; 192], address: usize) -> u16 {
    let hi = u16::from((data[address + 2] >> 6).max((data[address + 2] >> 2) & 3));
    ((hi << 8) | u16::from(data[address])) + 1
}

fn kysona_ui(data: &mut [u8; 192], ui: &mut egui::Ui) {
    let mut count = data[2];
    let mut active = data[4] + 1;
    active_dpi(
        ui,
        kysona_dpi_step(data, 0x0c + 4 * usize::from(active - 1)) * 50,
        ux::BLUE,
    );
    let mut rate = data[0];
    if pick(
        ui,
        "Taxa de resposta",
        &mut rate,
        &[(8, "125 Hz"), (4, "250 Hz"), (2, "500 Hz"), (1, "1000 Hz")],
    ) {
        put(data, 0, &[rate]);
    }
    stage_controls(ui, &mut count, &mut active);
    ui.horizontal_wrapped(|ui| {
        for stage in 1..=count {
            let offset = 4 * usize::from(stage - 1);
            let dpi_address = 0x0c + offset;
            let color_address = 0x2c + offset;
            let mut step = kysona_dpi_step(data, dpi_address);
            let mut color: [u8; 3] = data[color_address..color_address + 3].try_into().unwrap();
            dpi_stage(ui, stage, &mut active, ux::BLUE, color, |ui| {
                if ui
                    .add(
                        egui::DragValue::new(&mut step)
                            .range(1..=520)
                            .custom_formatter(|step, _| format!("{}", step as u16 * 50))
                            .custom_parser(|text| {
                                text.parse::<f64>().ok().map(|dpi| (dpi / 50.0).round())
                            }),
                    )
                    .changed()
                {
                    let [low, high] = (step - 1).to_le_bytes();
                    put(data, dpi_address, &[low, low, (high << 2) | (high << 6)]);
                }
                if ui
                    .color_edit_button_srgb(&mut color)
                    .on_hover_text("Cor do estágio")
                    .changed()
                {
                    put(data, color_address, &color);
                }
            });
        }
    });
    if count != data[2] || active - 1 != data[4] {
        put(data, 2, &[count]);
        put(data, 4, &[active - 1]);
    }
}

fn kysona_sensor_ui(data: &mut [u8; 192], ui: &mut egui::Ui) {
    let mut lift = data[0x0a];
    if pick(
        ui,
        "Altura de rastreio",
        &mut lift,
        &[(1, "1 mm"), (2, "2 mm")],
    ) {
        put(data, 0x0a, &[lift]);
    }
    let mut bounce = data[0xa9];
    if ui
        .add(
            egui::DragValue::new(&mut bounce)
                .range(0..=20)
                .prefix("Debounce ")
                .suffix(" ms")
                .clamp_existing_to_range(false),
        )
        .changed()
    {
        put(data, 0xa9, &[bounce]);
    }
    for (address, label) in [
        (0xab, "Motion Sync"),
        (0xaf, "Correção de ângulo"),
        (0xb1, "Filtro de ondulação"),
        (0xb5, "Pico de desempenho"),
        (0xb9, "Sensor em alto desempenho"),
    ] {
        let mut enabled = data[address] == 1;
        if ui.checkbox(&mut enabled, label).changed() {
            put(data, address, &[enabled.into()]);
        }
    }
}

fn kysona_buttons_ui(data: &mut [u8; 192], slot: usize, ui: &mut egui::Ui) {
    const ACTIONS: [([u8; 3], &str); 12] = [
        ([0, 0, 0], "Desativar"),
        ([1, 1, 0], "Clique esquerdo"),
        ([1, 2, 0], "Clique direito"),
        ([1, 4, 0], "Clique central"),
        ([1, 8, 0], "Voltar"),
        ([1, 16, 0], "Avançar"),
        ([2, 1, 0], "Alternar DPI"),
        ([2, 2, 0], "Aumentar DPI"),
        ([2, 3, 0], "Reduzir DPI"),
        ([7, 0, 0], "Alternar taxa"),
        ([0x0b, 1, 0], "Rolar para cima"),
        ([0x0b, 2, 0], "Rolar para baixo"),
    ];
    ui.push_id(slot, |ui| {
        let address = 0x60 + 4 * slot;
        let mut selected = ACTIONS
            .iter()
            .position(|(bytes, _)| data[address..address + 3] == *bytes)
            .map_or(255, |i| i as u8);
        let choices = ACTIONS
            .iter()
            .enumerate()
            .map(|(i, (_, label))| (i as u8, *label))
            .collect::<Vec<_>>();
        if pick(ui, "Função", &mut selected, &choices) {
            put(data, address, &ACTIONS[usize::from(selected)].0);
        }
    });
    if !(0..6).any(|slot| data[0x60 + 4 * slot..0x63 + 4 * slot] == [1, 1, 0]) {
        ui.label("Mantenha um botão com clique esquerdo para aplicar.");
    }
}

fn delux_dpi(raw: u16) -> u16 {
    if raw <= 50 {
        raw * 100
    } else {
        raw.saturating_sub(39).saturating_mul(500)
    }
}

fn delux_buttons_ui(
    draft: &mut DeluxSettings,
    has_reference: bool,
    slot: usize,
    ui: &mut egui::Ui,
) {
    const ACTIONS: &[([u8; 4], &str)] = &[
        ([0x11, 1, 0, 0], "Clique esquerdo"),
        ([0x11, 2, 0, 0], "Clique direito"),
        ([0x11, 4, 0, 0], "Clique central"),
        ([0x11, 8, 0, 0], "Voltar"),
        ([0x11, 16, 0, 0], "Avançar"),
        ([0x12, 1, 0, 0], "Rolar para cima"),
        ([0x12, 255, 0, 0], "Rolar para baixo"),
        ([0x41, 0, 0, 0], "Alternar DPI"),
        ([0x41, 1, 0, 0], "Aumentar DPI"),
        ([0x41, 2, 0, 0], "Reduzir DPI"),
        ([0x22, 8, 0, 0], "Reproduzir ou pausar"),
        ([0x22, 16, 0, 0], "Silenciar"),
        ([0x22, 64, 0, 0], "Aumentar volume"),
        ([0x22, 128, 0, 0], "Diminuir volume"),
        ([0x50, 1, 0, 0], "Desativar"),
    ];
    if draft.buttons_read {
        ui.label("Mapa lido do Delux.");
    } else if has_reference {
        ui.label("Cópia local do último mapa enviado por esta conexão.");
    } else {
        ui.label("O mapa atual está indisponível. Aplicar a partir do padrão substitui as funções atuais dos botões.");
    }
    if ui.button("Usar mapa padrão").clicked() {
        draft.buttons = Some(DeluxButtons::factory());
    }
    let Some(map) = &mut draft.buttons else {
        return;
    };
    let record = &mut map.0[slot];
    let action_name = ACTIONS
        .iter()
        .find(|(action, _)| action == record)
        .map(|(_, name)| *name)
        .unwrap_or(if record[0] == 0x21 {
            "Tecla"
        } else {
            "Personalizado"
        });
    ui.horizontal(|ui| {
        ui.label("Função");
        egui::ComboBox::from_id_salt(("delux-button", slot))
            .selected_text(action_name)
            .show_ui(ui, |ui| {
                for &(value, name) in ACTIONS {
                    ui.selectable_value(record, value, name);
                }
                if ui.selectable_label(record[0] == 0x21, "Tecla").clicked() && record[0] != 0x21 {
                    *record = [0x21, 0, 4, 0];
                }
            });
        if record[0] == 0x21 {
            egui::ComboBox::from_id_salt(("delux-key", slot))
                .selected_text(format!("Tecla {}", record[2]))
                .show_ui(ui, |ui| {
                    for code in 4..=0x65 {
                        ui.selectable_value(&mut record[2], code, format!("Tecla {code}"));
                    }
                });
        }
    });
    if !map.has_left_click() {
        ui.label("Mantenha um botão com clique esquerdo para aplicar.");
    }
}

fn delux_ui(data: &mut [u8; 520], ui: &mut egui::Ui) {
    let original_count = data[11] & 15;
    let mut count = original_count;
    let original_active = (data[11] >> 4).clamp(1, count);
    let mut active = original_active;
    let active_address = 13 + 2 * usize::from(original_active - 1);
    let active_dpi_bytes = [data[active_address], data[active_address + 1]];
    active_dpi(
        ui,
        delux_dpi(u16::from_le_bytes(active_dpi_bytes)),
        ux::GREEN,
    );
    let mut rate = data[10] & 15;
    if pick(
        ui,
        "Taxa de resposta",
        &mut rate,
        &[(1, "125 Hz"), (2, "250 Hz"), (3, "500 Hz"), (4, "1000 Hz")],
    ) {
        data[10] = (data[10] & 0xf0) | rate;
    }
    stage_controls(ui, &mut count, &mut active);
    for stage in original_count..count {
        let address = 13 + 2 * usize::from(stage);
        if data[address..address + 2] == [0, 0] {
            data[address..address + 2].copy_from_slice(&active_dpi_bytes);
        }
    }
    ui.horizontal_wrapped(|ui| {
        for stage in 1..=count {
            let offset = usize::from(stage - 1);
            let dpi_address = 13 + 2 * offset;
            let color_address = 45 + 3 * offset;
            let mut raw =
                u16::from_le_bytes(data[dpi_address..dpi_address + 2].try_into().unwrap());
            let mut color: [u8; 3] = data[color_address..color_address + 3].try_into().unwrap();
            dpi_stage(ui, stage, &mut active, ux::GREEN, color, |ui| {
                if ui
                    .add(
                        egui::DragValue::new(&mut raw)
                            .range(1..=59)
                            .clamp_existing_to_range(false)
                            .custom_formatter(|raw, _| delux_dpi(raw as u16).to_string())
                            .custom_parser(|text| {
                                let dpi = text.parse::<u16>().ok()?.clamp(100, 10000);
                                Some(f64::from(if dpi <= 5000 {
                                    (dpi + 50) / 100
                                } else {
                                    (39 + (dpi + 250) / 500).max(51)
                                }))
                            }),
                    )
                    .changed()
                {
                    data[dpi_address..dpi_address + 2].copy_from_slice(&raw.to_le_bytes());
                }
                if ui
                    .color_edit_button_srgb(&mut color)
                    .on_hover_text("Cor do estágio")
                    .changed()
                {
                    data[color_address..color_address + 3].copy_from_slice(&color);
                }
            });
        }
    });
    if count != original_count || active != original_active {
        data[11] = (active << 4) | count;
    }
}

fn delux_lighting_ui(data: &mut [u8; 520], ui: &mut egui::Ui) {
    pick(
        ui,
        "Efeito",
        &mut data[69],
        &[
            (0, "Desligado"),
            (2, "Fixo"),
            (3, "Respiração"),
            (5, "Neon"),
        ],
    );
    ui.horizontal(|ui| {
        ui.label("Brilho");
        let mut percent = (u16::from(data[72]) * 100 + 127) / 255;
        if ui
            .add(egui::Slider::new(&mut percent, 0..=100).suffix("%"))
            .changed()
        {
            data[72] = ((percent * 255 + 50) / 100) as u8;
        }
        if matches!(data[69], 2 | 3) {
            ui.label("Cor");
            let mut color: [u8; 3] = data[73..76].try_into().unwrap();
            if ui.color_edit_button_srgb(&mut color).changed() {
                data[73..76].copy_from_slice(&color);
            }
        }
    });
}

#[cfg(test)]
#[test]
fn mouse_editors_keep_the_dpi_and_pending_actions_visible_in_a_small_window() {
    let context = egui::Context::default();
    ux::configure(&context);
    let photos = DevicePhotos::load(&context);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0));
    for tab in [Tab::Kysona, Tab::Delux] {
        let (saved, edited) = if tab == Tab::Kysona {
            let mut data = [0; 192];
            data[0] = 1;
            data[2] = 1;
            data[0x0c] = 15;
            let saved = Settings::Kysona(data);
            data[0] = 2;
            (saved, Settings::Kysona(data))
        } else {
            let mut config = [0; 520];
            config[10] = 4;
            config[11] = 0x11;
            config[13] = 8;
            let saved = Settings::Delux(Box::new(DeluxSettings {
                config,
                buttons: None,
                buttons_read: false,
            }));
            config[10] = 3;
            let edited = Settings::Delux(Box::new(DeluxSettings {
                config,
                buttons: None,
                buttons_read: false,
            }));
            (saved, edited)
        };
        let mut panel = Panel {
            snapshot: Some(Snapshot {
                settings: saved,
                wired: false,
                notice: None,
            }),
            draft: Some(edited),
            ..Default::default()
        };
        let output = context.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |context| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 20)))
                    .show(context, |ui| {
                        panel.show(tab, ui, &photos, DeviceLink::Wireless, None)
                    });
            },
        );
        let position = |label| {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => {
                        let bounds = text.visual_bounding_rect();
                        assert!(screen.contains_rect(bounds), "{label}: {bounds:?}");
                        assert!(clipped.clip_rect.intersects(bounds), "{label} was clipped");
                        Some(bounds.center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{label} not rendered for {}", tab.label()))
        };
        assert!(position("DPI ativo").x > position(tab.label()).x);
        assert!(position("Aplicar ao mouse").y > position("Estágio 1 · ativo").y);
    }
}
