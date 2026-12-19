use crate::i18n::Lang;
use std::path::{Path, PathBuf};

pub fn system_lang_is_arabic() -> bool {
    std::env::var("LANG")
        .map(|l| l.starts_with("ar"))
        .unwrap_or(false)
}
pub fn clipboard_files() -> Option<(Vec<PathBuf>, bool)> {
    None
}
pub fn set_context_menu(_on: bool, _lang: Lang) -> std::io::Result<()> {
    Ok(())
}
pub fn accent() -> Option<(String, String)> {
    None
}
pub fn keep_awake(_on: bool) {}
pub fn play_sound(_ok: bool) {}
pub fn shutdown(_start: bool) -> Result<(), String> {
    Ok(())
}
pub fn set_run_once(_on: bool) {}
pub fn is_win11() -> bool {
    false
}
pub fn set_jump_list(_lang: Lang) {}
pub fn open_folder(path: &Path) {
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}
