//! Paths and types seen in live telemetry. Values stay in the live snapshot.
use crate::Property;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const FILE_NAME: &str = "telemetry-fields.json";

#[derive(Clone)]
pub struct Registry(Arc<Mutex<Fields>>);

#[derive(Deserialize, Serialize)]
struct Fields {
    schema: String,
    paths: BTreeMap<String, String>,
    #[serde(skip)]
    path: Option<PathBuf>,
    #[serde(skip)]
    dirty: bool,
}

impl Registry {
    pub fn open(settings_path: Option<&Path>, schema: &str) -> Result<Self> {
        let path = settings_path.map(|settings| settings.with_file_name(FILE_NAME));
        let mut fields = Fields {
            schema: schema.to_owned(),
            paths: BTreeMap::new(),
            path,
            dirty: false,
        };
        if let Some(path) = &fields.path {
            match fs::read(path) {
                Ok(data) => {
                    let saved: Fields = serde_json::from_slice(&data)
                        .context("Could not read the telemetry field registry")?;
                    if saved.schema == schema {
                        fields.paths = saved.paths;
                    } else {
                        fields.save()?;
                    }
                }
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(Self(Arc::new(Mutex::new(fields))))
    }

    pub fn paths(&self) -> BTreeMap<String, String> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .paths
            .clone()
    }

    pub fn observe(&self, properties: &BTreeMap<String, Property>) -> bool {
        let mut fields = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut changed = false;
        for (path, property) in properties {
            if fields
                .paths
                .get(path)
                .is_some_and(|kind| kind == property.kind)
            {
                continue;
            }
            fields.paths.insert(path.clone(), property.kind.to_owned());
            changed = true;
        }
        fields.dirty |= changed;
        changed
    }

    pub fn save(&self) -> Result<()> {
        let mut fields = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if fields.dirty {
            fields.save()?;
            fields.dirty = false;
        }
        Ok(())
    }

    pub fn remove(settings_path: &Path) -> Result<()> {
        match fs::remove_file(settings_path.with_file_name(FILE_NAME)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error).context("Could not remove the telemetry field registry"),
        }
    }
}

impl Fields {
    fn save(&self) -> Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let parent = path.parent().context("Missing registry directory")?;
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(&mut file, self)?;
        file.write_all(b"\n")?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Value;

    #[test]
    fn registry_survives_restart_and_resets_when_the_schema_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let registry = Registry::open(Some(&path), "v1-schema-a").unwrap();
        let properties = BTreeMap::from([(
            "actor.name".into(),
            Property {
                kind: "string",
                value: Value::Text("never save this value".into()),
            },
        )]);
        assert!(registry.observe(&properties));
        assert!(!registry.observe(&properties));
        registry.save().unwrap();
        let file = fs::read_to_string(path.with_file_name(FILE_NAME)).unwrap();
        assert!(!file.contains("never save this value"));
        assert_eq!(
            Registry::open(Some(&path), "v1-schema-a").unwrap().paths()["actor.name"],
            "string"
        );
        assert!(
            Registry::open(Some(&path), "v1-schema-b")
                .unwrap()
                .paths()
                .is_empty()
        );
        assert!(
            Registry::open(Some(&path), "v1-schema-a")
                .unwrap()
                .paths()
                .is_empty()
        );
        Registry::remove(&path).unwrap();
        assert!(!path.with_file_name(FILE_NAME).exists());
    }
}
