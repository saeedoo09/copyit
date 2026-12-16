//! Windows integration, with harmless stand-ins elsewhere so the app can be
//! built and its UI tried on other systems during development.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::*;

/// A portable copy keeps its data in `data` beside the program. The zip
/// ships a file named `portable` next to copyit.exe to say so.
pub fn portable_data_dir() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    dir.join("portable").exists().then(|| dir.join("data"))
}
