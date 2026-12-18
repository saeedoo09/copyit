//! Copies one file: through a hidden partial file, hashed on the way,
//! read back from disk to compare, then given its real name.

use crate::error::FailKind;
use crate::platform::{self, AlignedBuf};
use crate::progress::Stage;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

const CHUNK: usize = 1 << 20;

/// Why copying one file stopped early.
#[derive(Debug)]
pub enum Stop {
    Cancel,
    Skip,
    /// The destination appeared after the conflict check.
    Collision,
    /// Worth another try, depending on the policy.
    Fail(FailKind),
    /// The copy is in place but the original could not be deleted (move).
    /// Trying again would copy it again, so this is final.
    FailFinal(FailKind),
}

impl From<io::Error> for Stop {
    fn from(e: io::Error) -> Self {
        Stop::Fail(FailKind::from_io(&e))
    }
}

/// What the copy loop needs from the job: progress, and a place to stop.
pub trait Ctx {
    /// Waits while paused; tells the loop to stop on cancel or skip.
    fn checkpoint(&self, index: usize) -> Result<(), Stop>;
    fn add(&self, index: usize, n: u64);
    fn stage(&self, index: usize, stage: Stage);
}

pub struct Req<'a> {
    pub index: usize,
    pub src: &'a Path,
    pub dst: &'a Path,
    pub verify: bool,
    pub keep_meta: bool,
    pub moving: bool,
    /// Source and destination are on the same drive, so a move can rename.
    pub same_volume: bool,
    /// Overwriting was explicitly chosen for this destination.
    pub replace: bool,
}

pub enum Done {
    Copied { verified: bool },
    Renamed,
}

fn is_cross_device(e: &io::Error) -> bool {
    #[cfg(windows)]
    {
        e.raw_os_error() == Some(17) // ERROR_NOT_SAME_DEVICE
    }
    #[cfg(unix)]
    {
        e.raw_os_error() == Some(libc::EXDEV)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = e;
        false
    }
}

pub fn copy_file(ctx: &dyn Ctx, r: &Req) -> Result<Done, Stop> {
    if r.moving && r.same_volume {
        ctx.checkpoint(r.index)?;
        if r.replace {
            platform::make_writable(r.dst);
        }
        let renamed = if r.replace {
            fs::rename(r.src, r.dst)
        } else {
            platform::rename_no_replace(r.src, r.dst)
        };
        match renamed {
            Ok(()) => return Ok(Done::Renamed),
            Err(e) if is_cross_device(&e) => {}
            Err(e) if !r.replace && platform::is_already_exists(&e) => return Err(Stop::Collision),
            Err(e) => return Err(e.into()),
        }
    }

    let src_meta = fs::metadata(r.src)?;
    let part = crate::naming::partial_path(r.src, r.dst);
    let verified = match write_and_check(ctx, r, &src_meta, &part) {
        Ok(v) => v,
        Err(e) => {
            let _ = fs::remove_file(&part);
            return Err(e);
        }
    };

    if r.replace {
        platform::make_writable(r.dst);
    }
    let placed = if r.replace {
        fs::rename(&part, r.dst)
    } else {
        platform::rename_no_replace(&part, r.dst)
    };
    if let Err(e) = placed {
        let _ = fs::remove_file(&part);
        if !r.replace && platform::is_already_exists(&e) {
            return Err(Stop::Collision);
        }
        return Err(e.into());
    }
    finish_attributes(r, &src_meta);

    if r.moving {
        platform::make_writable(r.src);
        if let Err(e) = fs::remove_file(r.src) {
            return Err(Stop::FailFinal(FailKind::from_io(&e)));
        }
    }
    Ok(Done::Copied { verified })
}

#[cfg(windows)]
fn finish_attributes(r: &Req, src_meta: &fs::Metadata) {
    // The partial file was hidden; give the copy the original's attributes,
    // or plain ones when the user does not want them kept.
    if r.keep_meta {
        let _ = platform::copy_attributes(src_meta, r.dst);
    } else {
        platform::plain_attributes(r.dst);
    }
}

#[cfg(not(windows))]
fn finish_attributes(r: &Req, src_meta: &fs::Metadata) {
    if r.keep_meta {
        let _ = platform::copy_attributes(src_meta, r.dst);
    }
}

/// Writes the partial file and, if asked, reads it back. Returns whether it
/// was verified.
fn write_and_check(
    ctx: &dyn Ctx,
    r: &Req,
    src_meta: &fs::Metadata,
    part: &Path,
) -> Result<bool, Stop> {
    let mut input = File::open(r.src)?;
    let mut out = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(part)?;
    platform::hide(part);
    let size = src_meta.len();
    if size > 0 {
        // Reserving the space up front fails fast on a full disk and keeps
        // the file in one piece.
        out.set_len(size)?;
    }

    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; CHUNK];
    let mut written: u64 = 0;
    loop {
        ctx.checkpoint(r.index)?;
        let n = match input.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        };
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        written += n as u64;
        ctx.add(r.index, n as u64);
    }
    if written != size {
        out.set_len(written)?; // the source changed size while we read it
    }
    if r.keep_meta {
        let _ = platform::set_times(&out, src_meta);
    }
    out.sync_all()?;
    drop(out);

    if !r.verify {
        return Ok(false);
    }
    ctx.stage(r.index, Stage::Verifying);
    let again = hash_from_disk(ctx, r.index, part)?;
    if again != hasher.finalize() {
        return Err(Stop::Fail(FailKind::VerifyMismatch));
    }
    Ok(true)
}

fn hash_from_disk(ctx: &dyn Ctx, index: usize, path: &Path) -> Result<blake3::Hash, Stop> {
    let mut f = platform::open_uncached(path)?;
    let mut buf = AlignedBuf::new(CHUNK);
    let mut hasher = blake3::Hasher::new();
    loop {
        ctx.checkpoint(index)?;
        let n = match f.read(buf.bytes_mut()) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        };
        hasher.update(buf.slice(n));
        ctx.add(index, n as u64);
    }
    Ok(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Damages the partial file right before it is read back, the way a bad
    /// disk would.
    struct Corrupting<'a> {
        src: &'a Path,
        dst: &'a Path,
        seen_verify: Cell<bool>,
    }
    unsafe impl Sync for Corrupting<'_> {}

    impl Ctx for Corrupting<'_> {
        fn checkpoint(&self, _: usize) -> Result<(), Stop> {
            Ok(())
        }
        fn add(&self, _: usize, _: u64) {}
        fn stage(&self, _: usize, stage: Stage) {
            if stage == Stage::Verifying {
                self.seen_verify.set(true);
                let part = crate::naming::partial_path(self.src, self.dst);
                let mut data = fs::read(&part).unwrap();
                data[10] ^= 0xff;
                fs::write(&part, data).unwrap();
            }
        }
    }

    #[test]
    fn verification_catches_a_bad_copy() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("a.bin");
        fs::write(&src, vec![7u8; 100_000]).unwrap();
        let dst = t.path().join("b.bin");
        let ctx = Corrupting {
            src: &src,
            dst: &dst,
            seen_verify: Cell::new(false),
        };
        let req = Req {
            index: 0,
            src: &src,
            dst: &dst,
            verify: true,
            keep_meta: true,
            moving: false,
            same_volume: true,
            replace: false,
        };
        let r = copy_file(&ctx, &req);
        assert!(ctx.seen_verify.get());
        assert!(matches!(r, Err(Stop::Fail(FailKind::VerifyMismatch))));
        assert!(!dst.exists(), "a bad copy never gets the real name");
        assert!(!crate::naming::partial_path(&src, &dst).exists());
    }
}
