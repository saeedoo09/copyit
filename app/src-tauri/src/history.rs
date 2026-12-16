//! The last 100 jobs, newest first, in history.json.

use copyit_core::{FailKind, Item, Mode};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

pub const KEEP: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedFile {
    pub src: String,
    pub dst: String,
    pub reason: FailKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: u64,
    /// Unix seconds.
    pub started: u64,
    pub finished: u64,
    pub mode: Mode,
    pub items: Vec<Item>,
    pub dest: String,
    /// "finished", "errors" or "cancelled".
    pub status: String,
    pub files_total: u64,
    pub files_done: u64,
    pub bytes_total: u64,
    pub bytes_done: u64,
    pub verified: u64,
    pub skipped: u64,
    pub active_secs: u64,
    pub avg_speed: u64,
    pub failed: Vec<FailedFile>,
}

pub struct History {
    entries: Mutex<Vec<Entry>>,
    file: std::path::PathBuf,
}

impl History {
    pub fn load(dir: &Path) -> History {
        let file = dir.join("history.json");
        let entries = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        History {
            entries: Mutex::new(entries),
            file,
        }
    }

    fn save(&self, entries: &[Entry]) {
        if let Some(dir) = self.file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = self.file.with_extension("json.tmp");
        if let Ok(b) = serde_json::to_vec(entries) {
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(&tmp, &self.file);
            }
        }
    }

    pub fn add(&self, e: Entry) {
        let mut v = self.entries.lock().unwrap();
        v.retain(|x| x.id != e.id);
        v.insert(0, e);
        v.truncate(KEEP);
        self.save(&v);
    }

    pub fn list(&self) -> Vec<Entry> {
        self.entries.lock().unwrap().clone()
    }

    pub fn get(&self, id: u64) -> Option<Entry> {
        self.entries
            .lock()
            .unwrap()
            .iter()
            .find(|e| e.id == id)
            .cloned()
    }

    pub fn clear(&self) {
        let mut v = self.entries.lock().unwrap();
        v.clear();
        self.save(&v);
    }
}
