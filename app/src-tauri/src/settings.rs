//! Settings, saved as JSON in the data folder. Every field has a default, so
//! an old or partial file still loads.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// "auto" follows Windows, or "ar" / "en".
    pub lang: String,
    /// "auto", "light" or "dark".
    pub theme: String,
    /// "windows" or one of the built-in colors.
    pub accent: String,
    pub transparent: bool,
    /// "nothing", "close" or "shutdown".
    pub when_done: String,
    pub sound: bool,
    pub notifications: bool,
    pub queue_per_drive: bool,
    /// "ask", "replace_if_newer", "skip" or "keep_both".
    pub on_conflict: String,
    pub verify: bool,
    pub keep_meta: bool,
    /// "retry", "skip" or "ask".
    pub on_error: String,
    /// What pasting after Ctrl+X does: "ask", "move" or "copy".
    pub after_cut: String,
    pub context_menu: bool,
    pub auto_update: bool,
    /// The last three destinations, newest first.
    pub recent_places: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            lang: "auto".into(),
            theme: "auto".into(),
            accent: "windows".into(),
            transparent: true,
            when_done: "nothing".into(),
            sound: true,
            notifications: true,
            queue_per_drive: true,
            on_conflict: "ask".into(),
            verify: true,
            keep_meta: true,
            on_error: "retry".into(),
            after_cut: "ask".into(),
            context_menu: true,
            auto_update: true,
            recent_places: vec![],
        }
    }
}

impl Settings {
    pub fn load(dir: &Path) -> Settings {
        std::fs::read(file(dir))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join("settings.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, file(dir))
    }

    pub fn remember_place(&mut self, dest: &Path) {
        let s = dest.to_string_lossy().to_string();
        self.recent_places.retain(|p| p != &s);
        self.recent_places.insert(0, s);
        self.recent_places.truncate(3);
    }

    /// The engine's options for a new job.
    pub fn options(&self, copy_word: &str) -> copyit_core::Options {
        use copyit_core::{ConflictChoice as C, ConflictPolicy as P, ErrorPolicy as E};
        copyit_core::Options {
            verify: self.verify,
            keep_meta: self.keep_meta,
            on_conflict: match self.on_conflict.as_str() {
                "replace_if_newer" => P::Always(C::ReplaceIfNewer),
                "skip" => P::Always(C::Skip),
                "keep_both" => P::Always(C::KeepBoth),
                _ => P::Ask,
            },
            on_error: match self.on_error.as_str() {
                "skip" => E::SkipNow,
                "ask" => E::Ask,
                _ => E::RetryThenSkip,
            },
            copy_word: copy_word.into(),
            ..Default::default()
        }
    }
}

fn file(dir: &Path) -> PathBuf {
    dir.join("settings.json")
}
