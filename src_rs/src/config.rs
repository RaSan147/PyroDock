use anyhow::Result;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// JSON-backed config with dotted-key access and manual save.
pub struct Config {
    path: PathBuf,
    data: Map<String, Value>,
    dirty: bool,
}

impl Config {
    pub fn load(path: PathBuf) -> Self {
        let data = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        Self {
            path,
            data,
            dirty: false,
        }
    }

    pub fn default_path() -> PathBuf {
        if let Some(path) = std::env::args_os().nth(1) {
            return PathBuf::from(path);
        }
        PathBuf::from("config.rs.json")
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn get_path(&self, keys: &[&str]) -> Option<&Value> {
        let (first, rest) = keys.split_first()?;
        let mut node = self.data.get(*first)?;
        for key in rest {
            node = node.get(*key)?;
        }
        Some(node)
    }

    pub fn get(&self, keys: &[&str]) -> Option<&Value> {
        self.get_path(keys)
    }

    pub fn get_bool(&self, keys: &[&str]) -> Option<bool> {
        self.get(keys)?.as_bool()
    }

    pub fn get_str(&self, keys: &[&str]) -> Option<String> {
        self.get(keys)?.as_str().map(str::to_owned)
    }

    pub fn get_i64(&self, keys: &[&str]) -> Option<i64> {
        self.get(keys)?.as_i64()
    }

    pub fn set(&mut self, keys: &[&str], value: Value) {
        if keys.is_empty() {
            return;
        }
        let mut node = &mut self.data;
        for key in &keys[..keys.len() - 1] {
            if !node.contains_key(*key) || !node[*key].is_object() {
                node.insert((*key).into(), Value::Object(Map::new()));
            }
            node = node.get_mut(*key).unwrap().as_object_mut().unwrap();
        }
        let last = keys[keys.len() - 1];
        if node.get(last) != Some(&value) {
            node.insert(last.into(), value);
            self.dirty = true;
        }
    }

    pub fn set_scoped(&mut self, scope: &str, key: &str, value: Value) {
        self.set(&[scope, key], value);
    }

    pub fn get_scoped(&self, scope: &str, key: &str) -> Option<&Value> {
        self.get(&[scope, key])
    }

    pub fn save(&mut self) -> Result<()> {
        if !self.dirty {
            return Ok(());
        }
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&self.path, serde_json::to_string_pretty(&self.data)?)?;
        self.dirty = false;
        Ok(())
    }
}
