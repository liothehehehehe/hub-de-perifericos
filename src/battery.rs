use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub enum Charge {
    Level { level: u8, charging: bool },
    Usb,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct MouseCharge {
    pub wired: bool,
    pub charge: Charge,
    pub stale: bool,
    #[serde(default)]
    pub measured_at: Option<u64>,
}

impl MouseCharge {
    pub fn detail(self) -> String {
        match self.charge {
            Charge::Level { charging, .. } if !self.stale && self.age() < 60 => if charging {
                "Leitura atual · carregando"
            } else {
                "Leitura atual"
            }
            .into(),
            Charge::Level { .. } if self.measured_at.is_none() => {
                "Última leitura disponível".into()
            }
            Charge::Level { .. } => {
                let minutes = self.age() / 60;
                if minutes == 0 {
                    "Última leitura há menos de 1 min".into()
                } else if minutes < 60 {
                    format!("Última leitura há {minutes} min")
                } else {
                    let hours = minutes / 60;
                    format!("Última leitura há {hours} h")
                }
            }
            Charge::Usb => "USB · porcentagem indisponível".into(),
            Charge::Unavailable => "Aguardando leitura da bateria".into(),
        }
    }

    fn age(self) -> u64 {
        self.measured_at
            .map_or(u64::MAX, |then| now().saturating_sub(then))
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
#[test]
fn old_mouse_reading_keeps_the_age_of_the_last_measurement() {
    let reading = MouseCharge {
        wired: false,
        charge: Charge::Level {
            level: 80,
            charging: false,
        },
        stale: true,
        measured_at: Some(now() - 185),
    };
    assert_eq!(reading.detail(), "Última leitura há 3 min");
    assert_eq!(
        MouseCharge {
            stale: false,
            measured_at: Some(now()),
            ..reading
        }
        .detail(),
        "Leitura atual"
    );
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub id: String,
    pub name: String,
    pub connection: &'static str,
    pub charge: Charge,
    pub stale: bool,
    pub measured_at: Option<u64>,
}

impl Reading {
    pub fn taskbar_stale(&self) -> bool {
        self.stale
            && self
                .measured_at
                .is_none_or(|timestamp| now().saturating_sub(timestamp) >= 45)
    }

    pub fn mouse(id: &str, name: &str, wired: bool, charge: Charge) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            connection: if wired {
                "Cabo USB"
            } else {
                "Receptor 2,4 GHz"
            },
            charge,
            stale: false,
            measured_at: matches!(charge, Charge::Level { .. }).then(now),
        }
    }

    pub fn status(&self) -> String {
        if self.stale
            && let Charge::Level { level, .. } = self.charge
        {
            return format!("{level}% · última leitura");
        }
        match self.charge {
            Charge::Level {
                level,
                charging: true,
            } => format!("{level}% · carregando"),
            Charge::Level {
                level,
                charging: false,
            } => format!("{level}%"),
            Charge::Usb => "Conectado por cabo · sem porcentagem".into(),
            Charge::Unavailable => "Sem leitura de bateria".into(),
        }
    }
}
