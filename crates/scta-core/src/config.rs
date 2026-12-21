use anyhow::{Context, Result, ensure};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{ErrorKind, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    Simulated,
    Live,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub name: String,
    pub port: String,
    pub baud_rate: u32,
    pub frequency_hz: u32,
    pub template: String,
    #[serde(default = "enabled")]
    pub auto_reconnect: bool,
    #[serde(default)]
    pub open_delay_ms: u32,
    #[serde(default)]
    pub after_open: String,
    #[serde(default)]
    pub ready_line: String,
    #[serde(default)]
    pub before_close: String,
    #[serde(default)]
    pub accept_game_actions: bool,
    #[serde(default = "enabled")]
    pub log_tx: bool,
    #[serde(default)]
    pub game_events: std::collections::BTreeSet<String>,
    #[serde(default)]
    pub connect_on_startup: bool,
}

pub const MOCK_PORT: &str = "mock://recorder";

fn enabled() -> bool {
    true
}

impl Default for Device {
    fn default() -> Self {
        Self {
            auto_reconnect: enabled(),
            open_delay_ms: 0,
            after_open: String::new(),
            ready_line: String::new(),
            before_close: String::new(),
            accept_game_actions: false,
            log_tx: true,
            game_events: Default::default(),
            connect_on_startup: false,
            name: "Instrument panel".into(),
            port: MOCK_PORT.into(),
            baud_rate: 115200,
            frequency_hz: 10,
            template: r"SPEED={sim.speed:0.0}\r\n".into(),
        }
    }
}

impl Device {
    pub fn validate(&self) -> Result<()> {
        ensure!(!self.port.trim().is_empty(), "Choose a port");
        ensure!(self.baud_rate > 0, "Baud rate must be positive");
        ensure!(
            (1..=60).contains(&self.frequency_hz),
            "Frequency must be 1–60 Hz"
        );
        ensure!(self.template.len() <= 4096, "Template exceeds 4096 bytes");
        ensure!(
            self.ready_line.len() <= 256 && !self.ready_line.contains(['\r', '\n']),
            "Ready line must be one line of at most 256 bytes"
        );
        ensure!(self.open_delay_ms <= 30000, "Open delay exceeds 30 seconds");
        ensure!(
            self.after_open.len() <= 4096 && self.before_close.len() <= 4096,
            "Lifecycle block exceeds 4096 bytes"
        );
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub schema_version: u32,
    pub source: Source,
    pub address: SocketAddr,
    #[serde(default)]
    pub remember_passphrase: bool,
    pub devices: Vec<Device>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: 1,
            source: Source::Simulated,
            address: SocketAddr::from(([127, 0, 0, 1], 2942)),
            remember_passphrase: false,
            devices: vec![Device::default()],
        }
    }
}
impl Config {
    pub fn path() -> Result<PathBuf> {
        Ok(ProjectDirs::from("", "", "SCTA")
            .context("Missing user configuration directory")?
            .config_dir()
            .join("settings.json"))
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            self.schema_version == 1,
            "Unsupported configuration version {}",
            self.schema_version
        );
        for device in &self.devices {
            device.validate()?;
        }
        Ok(())
    }
    pub fn load(path: &Path) -> Result<Self> {
        let bytes = match fs::read(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            other => other?,
        };
        let config: Self = serde_json::from_slice(&bytes)?;
        config.validate()?;
        Ok(config)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let parent = path.parent().context("Missing configuration directory")?;
        fs::create_dir_all(parent)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(&mut tmp, self)?;
        tmp.write_all(b"\n")?;
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_device_settings_keep_the_protocol_and_enable_recovery() {
        let old = r#"{"name":"Hull C","port":"COM7","baudRate":9600,"frequencyHz":10,"template":"SPEED={speed}"}"#;
        let device: Device = serde_json::from_str(old).unwrap();
        assert!(device.auto_reconnect);
        assert!(device.after_open.is_empty() && device.before_close.is_empty());
        assert!(!device.accept_game_actions);
        assert!(!device.connect_on_startup);
        assert_eq!(device.open_delay_ms, 0);
        assert!(device.ready_line.is_empty());
        assert_eq!(device.port, "COM7");
    }
    #[test]
    fn old_settings_leave_passphrase_storage_off() {
        let old = r#"{"schemaVersion":1,"source":"Live","address":"127.0.0.1:2942","devices":[]}"#;
        let config: Config = serde_json::from_str(old).unwrap();
        assert!(!config.remember_passphrase);
    }
    #[test]
    fn round_trip_atomic_replace_and_corruption() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut config = Config::load(&path).unwrap();
        config.save(&path).unwrap();
        config.remember_passphrase = true;
        config.devices[0].frequency_hz = 59;
        config.devices[0].auto_reconnect = false;
        config.devices[0].open_delay_ms = 1500;
        config.devices[0].ready_line = "READY".into();
        config.devices[0].after_open = "HELLO".into();
        config.devices[0].accept_game_actions = true;
        config.devices[0].connect_on_startup = true;
        config.devices[0].before_close = "RESET".into();
        config.devices.push(Device {
            name: "Second instrument".into(),
            port: "COM15".into(),
            ..Device::default()
        });
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        config.devices.clear();
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        config.schema_version = 2;
        assert!(config.save(&path).is_err());
        fs::write(&path, b"{").unwrap();
        assert!(Config::load(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{");
    }
}
