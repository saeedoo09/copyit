//! Why a file could not be copied, in a form the UI can translate.

use serde::{Deserialize, Serialize};
use std::io;

/// The reason a file failed. The UI turns each kind into a sentence in the
/// user's language; `Other` carries the OS error code for the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "code", rename_all = "snake_case")]
pub enum FailKind {
    /// The file is open in another program (sharing or lock violation).
    InUse,
    /// No permission to read the source or write the destination.
    AccessDenied,
    /// The destination ran out of space.
    DiskFull,
    /// The source disappeared between scanning and copying.
    NotFound,
    /// The drive, USB stick or network share went away.
    Disconnected,
    /// The copy read back from disk does not match the original.
    VerifyMismatch,
    /// A linked folder (symlink or junction) that copyIT does not follow.
    LinkedFolder,
    /// Anything else, with the raw OS error code when there is one.
    Other(i32),
}

impl FailKind {
    pub fn from_io(err: &io::Error) -> FailKind {
        if let Some(code) = err.raw_os_error() {
            if let Some(kind) = from_os_code(code) {
                return kind;
            }
        }
        match err.kind() {
            io::ErrorKind::NotFound => FailKind::NotFound,
            io::ErrorKind::PermissionDenied => FailKind::AccessDenied,
            io::ErrorKind::StorageFull => FailKind::DiskFull,
            _ => FailKind::Other(err.raw_os_error().unwrap_or(0)),
        }
    }

    /// Whether trying again can help. A full disk or a missing file will not
    /// fix themselves in a second, so those fail at once.
    pub fn worth_retrying(self) -> bool {
        !matches!(
            self,
            FailKind::DiskFull | FailKind::NotFound | FailKind::LinkedFolder
        )
    }
}

#[cfg(windows)]
fn from_os_code(code: i32) -> Option<FailKind> {
    Some(match code {
        32 | 33 => FailKind::InUse,     // SHARING_VIOLATION, LOCK_VIOLATION
        5 => FailKind::AccessDenied,    // ACCESS_DENIED
        39 | 112 => FailKind::DiskFull, // HANDLE_DISK_FULL, DISK_FULL
        2 | 3 => FailKind::NotFound,    // FILE_NOT_FOUND, PATH_NOT_FOUND
        21 | 55 | 1167 | 53 | 64 | 59 | 1231 => FailKind::Disconnected, // NOT_READY, DEV_NOT_EXIST, DEVICE_NOT_CONNECTED, network
        _ => return None,
    })
}

#[cfg(unix)]
fn from_os_code(code: i32) -> Option<FailKind> {
    Some(match code {
        libc::ETXTBSY | libc::EBUSY => FailKind::InUse,
        libc::EACCES | libc::EPERM | libc::EROFS => FailKind::AccessDenied,
        libc::ENOSPC | libc::EDQUOT => FailKind::DiskFull,
        libc::ENOENT => FailKind::NotFound,
        libc::EIO | libc::ENODEV | libc::ENXIO => FailKind::Disconnected,
        _ => return None,
    })
}

#[cfg(not(any(windows, unix)))]
fn from_os_code(_code: i32) -> Option<FailKind> {
    None
}

/// Why a whole job could not start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StartError {
    /// Nothing was given to copy.
    Empty,
    /// A folder would be copied into itself or one of its subfolders.
    DestInsideSource { source: String },
    /// The destination folder does not exist and could not be created.
    BadDestination { code: i32 },
}
