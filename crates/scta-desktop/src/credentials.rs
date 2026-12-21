use anyhow::{Context, Result, bail};
use scta_core::config::Config;
use std::{net::SocketAddr, path::Path};

pub enum Change {
    Keep,
    Store(String),
    Forget,
}

pub fn load(path: &Path, address: SocketAddr) -> Result<Option<String>> {
    let expected_address = address.to_string();
    let password = native::read(path)?;
    Ok(password.and_then(|value| {
        let (address, passphrase) = value.split_once('\n')?;
        (address == expected_address).then(|| passphrase.to_owned())
    }))
}

pub fn save(path: &Path, config: &Config, change: Change) -> Result<()> {
    let value = match change {
        Change::Keep => return config.save(path),
        Change::Store(passphrase) => {
            scta_telemetry::validate_passphrase(&passphrase)
                .context("Could not remember the game passphrase")?;
            Some(format!("{}\n{passphrase}", config.address))
        }
        Change::Forget => None,
    };

    let previous = native::read(path)?;
    if value != previous {
        native::write(path, value.as_deref())?;
    }
    if let Err(error) = config.save(path) {
        if value != previous
            && let Err(restore) = native::write(path, previous.as_deref())
        {
            bail!("Could not save settings: {error:#}. Could not restore credential: {restore:#}");
        }
        return Err(error).context("Could not save settings");
    }
    Ok(())
}

#[cfg(windows)]
pub fn remove_saved_data(path: &Path) -> Result<()> {
    use std::{fs, io::ErrorKind};

    native::write(path, None)?;
    scta_core::registry::Registry::remove(path)?;
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context("Could not remove the SCTA settings file"),
    }
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod native {
    use super::*;
    use keyring::{Entry, Error};

    // Windows can lose updates when persisted credentials are accessed concurrently,
    // even when their target names differ. Serialize this process's vault calls.
    // https://github.com/open-source-cooperative/keyring-rs/issues/163
    #[cfg(windows)]
    static WINDOWS_VAULT_ACCESS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn entry(path: &Path) -> Result<Entry> {
        Entry::new("SCTA Game Telemetry", &path.to_string_lossy())
            .context("Could not open the OS credential store")
    }

    pub fn read(path: &Path) -> Result<Option<String>> {
        #[cfg(windows)]
        let _access = WINDOWS_VAULT_ACCESS
            .lock()
            .map_err(|_| anyhow::anyhow!("Windows credential store access lock was poisoned"))?;
        match entry(path)?.get_password() {
            Ok(passphrase) => Ok(Some(passphrase)),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(error).context("Could not read from the OS credential store"),
        }
    }

    pub fn write(path: &Path, value: Option<&str>) -> Result<()> {
        #[cfg(windows)]
        let _access = WINDOWS_VAULT_ACCESS
            .lock()
            .map_err(|_| anyhow::anyhow!("Windows credential store access lock was poisoned"))?;
        let entry = entry(path)?;
        match value {
            Some(passphrase) => entry
                .set_password(passphrase)
                .context("Could not save to the OS credential store"),
            None => match entry.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => Ok(()),
                Err(error) => Err(error).context("Could not remove the saved game passphrase"),
            },
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn concurrent_vault_entries_round_trip_and_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::thread::scope(|scope| {
            for worker in 0..8 {
                scope.spawn(move || {
                    let path = root.join(format!("worker-{worker}.json"));
                    for iteration in 0..20 {
                        let value = format!("test-only-passphrase-{worker}-{iteration}");
                        native::write(&path, Some(&value)).unwrap();
                        assert_eq!(
                            native::read(&path).unwrap().as_deref(),
                            Some(value.as_str())
                        );
                        native::write(&path, None).unwrap();
                        assert_eq!(native::read(&path).unwrap(), None);
                    }
                });
            }
        });
        for worker in 0..8 {
            assert_eq!(
                native::read(&root.join(format!("worker-{worker}.json"))).unwrap(),
                None
            );
        }
    }

    #[test]
    fn remembers_passphrase_in_the_windows_vault_and_can_remove_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut config = Config {
            remember_passphrase: true,
            ..Config::default()
        };
        let passphrase = "test-only-passphrase";
        save(&path, &config, Change::Store(passphrase.into())).unwrap();
        assert!(Config::load(&path).unwrap().remember_passphrase);
        assert!(!std::fs::read_to_string(&path).unwrap().contains(passphrase));
        assert_eq!(
            load(&path, config.address).unwrap().as_deref(),
            Some(passphrase)
        );
        assert_eq!(
            load(&path, "127.0.0.1:2943".parse().unwrap()).unwrap(),
            None
        );

        config.schema_version = 2;
        assert!(save(&path, &config, Change::Store("replacement".into())).is_err());
        assert_eq!(
            load(&path, config.address).unwrap().as_deref(),
            Some(passphrase)
        );

        config.schema_version = 1;
        config.remember_passphrase = false;
        save(&path, &config, Change::Forget).unwrap();
        assert!(!Config::load(&path).unwrap().remember_passphrase);
        assert_eq!(load(&path, config.address).unwrap(), None);
    }

    #[test]
    fn uninstall_cleanup_removes_only_scta_settings_and_credential() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let other_file = dir.path().join("notes.txt");
        std::fs::write(&other_file, b"keep me").unwrap();
        let config = Config {
            remember_passphrase: true,
            ..Config::default()
        };
        save(&path, &config, Change::Store("test-only-passphrase".into())).unwrap();

        remove_saved_data(&path).unwrap();
        assert!(!path.exists());
        assert_eq!(load(&path, config.address).unwrap(), None);
        assert!(other_file.is_file());
        remove_saved_data(&path).unwrap();
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod native {
    use super::*;

    pub fn read(_: &Path) -> Result<Option<String>> {
        bail!("This system does not provide a supported credential store")
    }

    pub fn write(_: &Path, _: Option<&str>) -> Result<()> {
        bail!("This system does not provide a supported credential store")
    }
}
