//! The few things that differ between Windows and other systems: drives,
//! free space, SSD detection, attributes, and reading past the OS cache.

use std::fs::{File, Metadata};
use std::io;
use std::path::{Path, PathBuf};

/// The nearest folder of `path` that exists, so a destination that will be
/// created still maps to a drive.
fn existing_ancestor(path: &Path) -> Option<PathBuf> {
    let mut p = Some(path);
    while let Some(cur) = p {
        if cur.exists() {
            return Some(cur.to_path_buf());
        }
        p = cur.parent();
    }
    None
}

// ---------------------------------------------------------------- Windows

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::*;
    use windows_sys::Win32::System::Ioctl::*;
    use windows_sys::Win32::System::IO::DeviceIoControl;

    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    /// `C:\` for anything on drive C, `\\server\share\` for a network share.
    pub fn volume_key(path: &Path) -> Option<String> {
        let base = existing_ancestor(path)?;
        let w = wide(&base);
        let mut buf = vec![0u16; 1024];
        let ok = unsafe { GetVolumePathNameW(w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
        if ok == 0 {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
        let s = std::ffi::OsString::from_wide(&buf[..len]);
        Some(s.to_string_lossy().to_uppercase())
    }

    pub fn available_space(path: &Path) -> Option<u64> {
        let base = existing_ancestor(path)?;
        let w = wide(&base);
        let mut free: u64 = 0;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                w.as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        (ok != 0).then_some(free)
    }

    /// Asks the drive whether it has a seek penalty. No penalty means SSD.
    pub fn is_ssd(path: &Path) -> Option<bool> {
        let key = volume_key(path)?;
        let letter = key.strip_suffix('\\')?;
        if letter.len() != 2 || !letter.ends_with(':') {
            return None; // network shares and mount folders: play it safe
        }
        let dev = wide(Path::new(&format!("\\\\.\\{letter}")));
        unsafe {
            let h = CreateFileW(
                dev.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            );
            if h == INVALID_HANDLE_VALUE {
                return None;
            }
            let query = STORAGE_PROPERTY_QUERY {
                PropertyId: StorageDeviceSeekPenaltyProperty,
                QueryType: PropertyStandardQuery,
                AdditionalParameters: [0],
            };
            let mut out: DEVICE_SEEK_PENALTY_DESCRIPTOR = std::mem::zeroed();
            let mut got = 0u32;
            let ok = DeviceIoControl(
                h,
                IOCTL_STORAGE_QUERY_PROPERTY,
                &query as *const _ as *const _,
                std::mem::size_of_val(&query) as u32,
                &mut out as *mut _ as *mut _,
                std::mem::size_of_val(&out) as u32,
                &mut got,
                std::ptr::null_mut(),
            );
            CloseHandle(h);
            (ok != 0).then_some(out.IncursSeekPenalty == 0)
        }
    }

    const KEPT: u32 = FILE_ATTRIBUTE_READONLY
        | FILE_ATTRIBUTE_HIDDEN
        | FILE_ATTRIBUTE_SYSTEM
        | FILE_ATTRIBUTE_ARCHIVE;

    fn set_attrs(path: &Path, attrs: u32) -> io::Result<()> {
        let w = wide(path);
        let attrs = if attrs == 0 {
            FILE_ATTRIBUTE_NORMAL
        } else {
            attrs
        };
        if unsafe { SetFileAttributesW(w.as_ptr(), attrs) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn copy_attributes(src: &Metadata, dst: &Path) -> io::Result<()> {
        set_attrs(dst, src.file_attributes() & KEPT)
    }

    pub fn hide(path: &Path) {
        let _ = set_attrs(path, FILE_ATTRIBUTE_HIDDEN);
    }

    pub fn plain_attributes(path: &Path) {
        let _ = set_attrs(path, FILE_ATTRIBUTE_ARCHIVE);
    }

    /// Clears read-only so the file can be replaced or deleted.
    pub fn make_writable(path: &Path) {
        if let Ok(m) = std::fs::symlink_metadata(path) {
            let a = m.file_attributes();
            if a & FILE_ATTRIBUTE_READONLY != 0 {
                let _ = set_attrs(path, a & !FILE_ATTRIBUTE_READONLY & KEPT);
            }
        }
    }

    pub const SECTOR_ALIGN: usize = 4096;

    /// Opens a file so reads come from the disk itself, not Windows' cache.
    /// Reads must use a buffer aligned to `SECTOR_ALIGN`.
    pub fn open_uncached(path: &Path) -> io::Result<File> {
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_NO_BUFFERING | FILE_FLAG_SEQUENTIAL_SCAN)
            .open(path)
    }

    pub fn set_times(file: &File, src: &Metadata) -> io::Result<()> {
        use std::os::windows::fs::FileTimesExt;
        let mut t = std::fs::FileTimes::new();
        if let Ok(m) = src.modified() {
            t = t.set_modified(m);
        }
        if let Ok(a) = src.accessed() {
            t = t.set_accessed(a);
        }
        if let Ok(c) = src.created() {
            t = t.set_created(c);
        }
        file.set_times(t)
    }

    /// Renames only when `dst` is free. Without `MOVEFILE_REPLACE_EXISTING`
    /// the move fails instead of replacing a file created after the check.
    pub fn rename_no_replace(src: &Path, dst: &Path) -> io::Result<()> {
        let s = wide(src);
        let d = wide(dst);
        if unsafe { MoveFileExW(s.as_ptr(), d.as_ptr(), 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ Unix

#[cfg(unix)]
mod imp {
    use super::*;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::os::unix::io::AsRawFd;

    pub fn volume_key(path: &Path) -> Option<String> {
        let base = existing_ancestor(path)?;
        std::fs::metadata(base)
            .ok()
            .map(|m| format!("dev:{}", m.dev()))
    }

    pub fn available_space(path: &Path) -> Option<u64> {
        let base = existing_ancestor(path)?;
        let c = std::ffi::CString::new(base.as_os_str().as_bytes()).ok()?;
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
            return None;
        }
        Some(s.f_bavail as u64 * s.f_frsize as u64)
    }

    pub fn is_ssd(_path: &Path) -> Option<bool> {
        None
    }

    pub fn copy_attributes(src: &Metadata, dst: &Path) -> io::Result<()> {
        let mode = src.permissions().mode() & 0o7777;
        std::fs::set_permissions(dst, std::fs::Permissions::from_mode(mode))
    }

    pub fn hide(_path: &Path) {}

    pub fn make_writable(path: &Path) {
        if let Ok(m) = std::fs::symlink_metadata(path) {
            let mut p = m.permissions();
            if p.readonly() {
                p.set_mode(p.mode() | 0o200);
                let _ = std::fs::set_permissions(path, p);
            }
        }
    }

    pub const SECTOR_ALIGN: usize = 1;

    /// Drops the file's pages from the cache (it was just synced, so they
    /// are clean) before reading it back.
    pub fn open_uncached(path: &Path) -> io::Result<File> {
        let f = File::open(path)?;
        #[cfg(target_os = "linux")]
        unsafe {
            libc::posix_fadvise(f.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED);
        }
        Ok(f)
    }

    pub fn set_times(file: &File, src: &Metadata) -> io::Result<()> {
        let mut t = std::fs::FileTimes::new();
        if let Ok(m) = src.modified() {
            t = t.set_modified(m);
        }
        if let Ok(a) = src.accessed() {
            t = t.set_accessed(a);
        }
        file.set_times(t)
    }

    /// Atomic rename that fails if `dst` already exists.
    pub fn rename_no_replace(src: &Path, dst: &Path) -> io::Result<()> {
        use std::ffi::CString;
        let s = CString::new(src.as_os_str().as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path has a NUL byte"))?;
        let d = CString::new(dst.as_os_str().as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path has a NUL byte"))?;
        #[cfg(target_os = "linux")]
        {
            loop {
                let rc = unsafe {
                    libc::renameat2(
                        libc::AT_FDCWD,
                        s.as_ptr(),
                        libc::AT_FDCWD,
                        d.as_ptr(),
                        libc::RENAME_NOREPLACE,
                    )
                };
                if rc == 0 {
                    return Ok(());
                }
                let err = io::Error::last_os_error();
                if err.raw_os_error() == Some(libc::EINTR) {
                    continue;
                }
                return Err(err);
            }
        }
        #[cfg(target_os = "macos")]
        {
            loop {
                let rc = unsafe { libc::renamex_np(s.as_ptr(), d.as_ptr(), libc::RENAME_EXCL) };
                if rc == 0 {
                    return Ok(());
                }
                let err = io::Error::last_os_error();
                if err.raw_os_error() == Some(libc::EINTR) {
                    continue;
                }
                return Err(err);
            }
        }
        #[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
        {
            let _ = (&s, &d);
            let is_dir = std::fs::symlink_metadata(src)
                .map(|m| m.is_dir())
                .unwrap_or(false);
            if !is_dir {
                std::fs::hard_link(src, dst)?;
                std::fs::remove_file(src)?;
                return Ok(());
            }
            if std::fs::symlink_metadata(dst).is_ok() {
                return Err(io::Error::from_raw_os_error(libc::EEXIST));
            }
            std::fs::rename(src, dst)
        }
    }
}

pub use imp::*;

/// Whether a rename failed because the destination already exists.
pub fn is_already_exists(e: &io::Error) -> bool {
    if e.kind() == io::ErrorKind::AlreadyExists {
        return true;
    }
    match e.raw_os_error() {
        #[cfg(windows)]
        Some(80 | 183) => true, // ERROR_FILE_EXISTS, ERROR_ALREADY_EXISTS
        #[cfg(unix)]
        Some(libc::EEXIST) => true,
        _ => false,
    }
}

/// Sets a folder's dates after its contents are written (writing files
/// changes the folder's modified date).
pub fn set_dir_times(path: &Path, src: &Metadata) -> io::Result<()> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Needed to open a folder as a handle.
        opts.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS);
    }
    #[cfg(unix)]
    {
        opts.write(false).read(true);
    }
    let dir = opts.open(path)?;
    set_times(&dir, src)
}

/// A buffer whose start is aligned for uncached reads.
pub struct AlignedBuf {
    raw: Vec<u8>,
    start: usize,
    len: usize,
}

impl AlignedBuf {
    pub fn new(len: usize) -> Self {
        let raw = vec![0u8; len + SECTOR_ALIGN];
        let start = raw.as_ptr().align_offset(SECTOR_ALIGN);
        AlignedBuf { raw, start, len }
    }
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        &mut self.raw[self.start..self.start + self.len]
    }
    pub fn slice(&self, n: usize) -> &[u8] {
        &self.raw[self.start..self.start + n]
    }
}
