use crate::credentials::{self, Change};
use scta_core::config::{Config, Device};
use std::{collections::BTreeMap, path::PathBuf};
use tokio::sync::oneshot;

#[derive(Clone)]
pub struct SavedSettings {
    pub config: Config,
    device_ids: Vec<usize>,
}

impl SavedSettings {
    pub fn new(config: Config, device_ids: Vec<usize>) -> Self {
        Self { config, device_ids }
    }

    pub fn update_devices(&mut self, changes: BTreeMap<usize, Option<Device>>) {
        for (id, device) in changes {
            match (self.device_ids.binary_search(&id), device) {
                (Ok(index), Some(device)) => self.config.devices[index] = device,
                (Ok(index), None) => {
                    self.device_ids.remove(index);
                    self.config.devices.remove(index);
                }
                (Err(index), Some(device)) => {
                    self.device_ids.insert(index, id);
                    self.config.devices.insert(index, device);
                }
                (Err(_), None) => {}
            }
        }
    }

    pub fn device(&self, id: usize) -> Option<&Device> {
        let index = self.device_ids.binary_search(&id).ok()?;
        self.config.devices.get(index)
    }
}

pub struct SaveRequest {
    pub explicit: bool,
    pub result: oneshot::Receiver<Result<SavedSettings, String>>,
}

impl SaveRequest {
    pub fn start(path: PathBuf, snapshot: SavedSettings, change: Change, explicit: bool) -> Self {
        let (tx, result) = oneshot::channel();
        tokio::task::spawn_blocking(move || {
            let result = credentials::save(&path, &snapshot.config, change)
                .map(|()| snapshot)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(result);
        });
        Self { explicit, result }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_updates_save_the_affected_profile_and_keep_its_identity() {
        let one = Device {
            name: "first".into(),
            ..Device::default()
        };
        let two = Device {
            name: "second".into(),
            ..Device::default()
        };
        let mut saved = SavedSettings::new(
            Config {
                devices: vec![one.clone(), two.clone()],
                ..Config::default()
            },
            vec![1, 3],
        );
        let new = Device {
            name: "new".into(),
            connect_on_startup: true,
            ..Device::default()
        };
        saved.update_devices(BTreeMap::from([(2, Some(new.clone())), (3, None)]));
        assert_eq!(saved.config.devices, [one.clone(), new.clone()]);
        saved.update_devices(BTreeMap::from([
            (1, None),
            (
                2,
                Some(Device {
                    connect_on_startup: false,
                    ..new
                }),
            ),
        ]));
        assert_eq!(saved.config.devices.len(), 1);
        assert_eq!(saved.config.devices[0].name, "new");
        assert!(!saved.config.devices[0].connect_on_startup);
    }
}
