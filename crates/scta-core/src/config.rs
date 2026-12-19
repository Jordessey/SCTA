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
}

pub const MOCK_PORT: &str = "mock://recorder";

impl Default for Device {
    fn default() -> Self {
        Self {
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
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub schema_version: u32,
    pub source: Source,
    pub address: SocketAddr,
    pub devices: Vec<Device>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: 1,
            source: Source::Simulated,
            address: SocketAddr::from(([127, 0, 0, 1], 2942)),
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
        ensure!(!self.devices.is_empty(), "Configuration needs a device");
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
    fn round_trip_atomic_replace_and_corruption() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut config = Config::load(&path).unwrap();
        config.save(&path).unwrap();
        config.devices[0].frequency_hz = 59;
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        config.schema_version = 2;
        assert!(config.save(&path).is_err());
        fs::write(&path, b"{").unwrap();
        assert!(Config::load(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{");
    }
}
