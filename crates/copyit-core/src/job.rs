//! Runs a job from scan to summary, and takes pause/skip/cancel from the UI.

use crate::copy::{self, Ctx, Done, Req, Stop};
use crate::progress::{Phase, Progress, Snapshot, Stage};
use crate::scan::{self, FilePlan, Plan};
use crate::{
    naming, platform, Conflict, ConflictAnswer, ConflictChoice, ConflictPolicy, Delegate,
    ErrorAnswer, ErrorPolicy, Event, FailKind, Failure, FileInfo, JobSpec, Mode, Outcome,
    SkipReason, SpaceAnswer, StartError, Summary,
};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

pub struct Job {
    spec: JobSpec,
    progress: Progress,
    paused: Mutex<bool>,
    wake: Condvar,
    cancelled: AtomicBool,
    skips: Mutex<HashSet<usize>>,
    verify: AtomicBool,
    /// Held while a conflict question is open, so only one shows at a time;
    /// holds the "do this for all" answer once given.
    for_all: Mutex<Option<ConflictChoice>>,
    asking_error: Mutex<()>,
}

struct Tally {
    failed: Mutex<Vec<Failure>>,
    verified: AtomicU64,
    skipped: AtomicU64,
}

impl Job {
    pub fn new(spec: JobSpec) -> Job {
        let verify = spec.options.verify;
        Job {
            spec,
            progress: Progress::new(),
            paused: Mutex::new(false),
            wake: Condvar::new(),
            cancelled: AtomicBool::new(false),
            skips: Mutex::new(HashSet::new()),
            verify: AtomicBool::new(verify),
            for_all: Mutex::new(None),
            asking_error: Mutex::new(()),
        }
    }

    pub fn spec(&self) -> &JobSpec {
        &self.spec
    }

    pub fn snapshot(&self) -> Snapshot {
        self.progress.snapshot()
    }

    pub fn pause(&self) {
        *self.paused.lock().unwrap() = true;
        self.progress.paused.store(true, Relaxed);
        self.progress.clock_stop();
    }

    pub fn resume(&self) {
        *self.paused.lock().unwrap() = false;
        self.progress.paused.store(false, Relaxed);
        self.progress.clock_start();
        self.wake.notify_all();
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Relaxed);
        self.wake.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Relaxed)
    }

    /// Skips one file in flight (an `index` from the snapshot).
    pub fn skip(&self, index: usize) {
        self.skips.lock().unwrap().insert(index);
        self.wake.notify_all();
    }

    /// Turns verification on or off for the files that start from now on.
    /// A move always verifies.
    pub fn set_verify(&self, on: bool) {
        self.verify.store(on, Relaxed);
    }

    fn sleep(&self, d: Duration) {
        let end = Instant::now() + d;
        let mut g = self.paused.lock().unwrap();
        while !self.is_cancelled() {
            let now = Instant::now();
            if now >= end {
                break;
            }
            g = self.wake.wait_timeout(g, end - now).unwrap().0;
        }
    }

    /// Pauses and cancels at the same points as `Ctx::checkpoint`, for work
    /// that is not one particular file.
    fn checkpoint_whole(&self) -> Result<(), Stop> {
        if self.is_cancelled() {
            return Err(Stop::Cancel);
        }
        let mut p = self.paused.lock().unwrap();
        while *p && !self.is_cancelled() {
            p = self.wake.wait(p).unwrap();
        }
        if self.is_cancelled() {
            Err(Stop::Cancel)
        } else {
            Ok(())
        }
    }

    fn has_pending_skip(&self, plan: &Plan, item: usize) -> bool {
        let skips = self.skips.lock().unwrap();
        skips
            .iter()
            .any(|&i| plan.files.get(i).map(|f| f.item == item).unwrap_or(false))
    }

    pub fn run(&self, d: &dyn Delegate) -> Result<Summary, StartError> {
        let opts = &self.spec.options;
        let moving = self.spec.mode == Mode::Move;
        self.progress.set_phase(Phase::Scanning);
        let plan = scan::scan(&self.spec, &|| self.is_cancelled(), &mut |files, bytes| {
            self.progress.scanning(files, bytes);
            d.event(Event::Scanning { files, bytes });
        })?;
        let tally = Tally {
            failed: Mutex::new(vec![]),
            verified: AtomicU64::new(0),
            skipped: AtomicU64::new(0),
        };
        if self.is_cancelled() {
            return Ok(self.summary(&plan, &tally));
        }

        let planned_verify = self.verify.load(Relaxed) || moving;
        self.progress
            .planned(plan.files.len() as u64, plan.bytes, planned_verify);
        d.event(Event::Planned {
            files: plan.files.len() as u64,
            bytes: plan.bytes,
            conflicts: plan.conflicts,
        });

        prepare_destinations(&plan)?;

        let same_volume = same_volume_flags(&plan);

        if opts.check_space && !space_ok(&plan, &same_volume, moving, d) {
            self.cancel();
            return Ok(self.summary(&plan, &tally));
        }

        self.progress.set_phase(Phase::Copying);
        self.progress.clock_start();

        // A move on one drive: rename whole folders when nothing is in the way.
        let mut whole = vec![false; plan.items.len()];
        if moving {
            for (i, it) in plan.items.iter().enumerate() {
                let is_dir = plan.dirs.iter().any(|d| d.item == i);
                if !is_dir
                    || !same_volume[i]
                    || plan.skipped_items.contains(&i)
                    || self.has_pending_skip(&plan, i)
                {
                    continue;
                }
                if self.checkpoint_whole().is_err() {
                    break;
                }
                if self.has_pending_skip(&plan, i) {
                    continue;
                }
                if platform::rename_no_replace(&it.src, &it.dst).is_ok() {
                    whole[i] = true;
                }
            }
        }

        if !self.is_cancelled() {
            for dir in &plan.dirs {
                if whole[dir.item] {
                    continue;
                }
                // A folder that cannot be made is reported like any other
                // failure; the files inside it will fail on their own too.
                if let Err(e) = fs::create_dir_all(&dir.dst) {
                    let reason = FailKind::from_io(&e);
                    tally.failed.lock().unwrap().push(Failure {
                        src: dir.src.clone(),
                        dst: dir.dst.clone(),
                        reason,
                    });
                    d.event(Event::FileDone {
                        src: dir.src.clone(),
                        dst: dir.dst.clone(),
                        size: 0,
                        outcome: Outcome::Failed { reason },
                    });
                }
            }
        }
        for (src, dst, reason) in &plan.skipped {
            tally.failed.lock().unwrap().push(Failure {
                src: src.clone(),
                dst: dst.clone(),
                reason: *reason,
            });
            d.event(Event::FileDone {
                src: src.clone(),
                dst: dst.clone(),
                size: 0,
                outcome: Outcome::Failed { reason: *reason },
            });
        }

        let workers = opts.parallel.unwrap_or_else(|| auto_parallel(&plan)).max(1);
        let next = AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..workers {
                s.spawn(|| loop {
                    let i = next.fetch_add(1, Relaxed);
                    if i >= plan.files.len() || self.is_cancelled() {
                        break;
                    }
                    self.file(i, &plan, &whole, &same_volume, planned_verify, &tally, d);
                });
            }
        });

        self.progress.set_phase(Phase::Finishing);
        // Children before parents: writing into a folder changes its dates.
        for dir in plan.dirs.iter().rev() {
            if whole[dir.item] {
                continue;
            }
            if opts.keep_meta && !self.is_cancelled() {
                let _ = platform::set_dir_times(&dir.dst, &dir.meta);
                let _ = platform::copy_attributes(&dir.meta, &dir.dst);
            }
            if moving && !self.is_cancelled() {
                let _ = fs::remove_dir(&dir.src); // only if now empty
            }
        }
        self.progress.clock_stop();
        self.progress.set_phase(Phase::Done);
        Ok(self.summary(&plan, &tally))
    }

    #[allow(clippy::too_many_arguments)]
    fn file(
        &self,
        i: usize,
        plan: &Plan,
        whole: &[bool],
        same_volume: &[bool],
        planned_verify: bool,
        tally: &Tally,
        d: &dyn Delegate,
    ) {
        let f = &plan.files[i];
        let opts = &self.spec.options;
        let moving = self.spec.mode == Mode::Move;
        let done = |outcome: Outcome, dst: &Path| {
            d.event(Event::FileDone {
                src: f.src.clone(),
                dst: dst.to_path_buf(),
                size: f.size,
                outcome,
            });
        };

        if whole[f.item] || f.done {
            self.progress
                .file_end(i, f.size, planned_verify, true, false);
            let outcome = if f.done {
                Outcome::Skipped {
                    reason: SkipReason::AlreadyDone,
                }
            } else {
                Outcome::Renamed
            };
            return done(outcome, &f.dst);
        }

        let mut dst = f.dst.clone();
        let mut replace = false;
        let mut check_conflict = true;
        let mut attempts = 0;
        loop {
            if check_conflict {
                check_conflict = false;
                if let Ok(existing) = fs::symlink_metadata(&dst) {
                    let Some(choice) = self.choose(f, &existing, plan.conflicts, d) else {
                        return; // cancelled
                    };
                    match choice {
                        ConflictChoice::Replace => replace = true,
                        ConflictChoice::KeepBoth => {
                            dst =
                                naming::keep_both(&dst, false, |p| fs::symlink_metadata(p).is_ok());
                            replace = false;
                            check_conflict = true;
                            continue;
                        }
                        ConflictChoice::Skip => {
                            self.progress
                                .file_end(i, f.size, planned_verify, false, false);
                            tally.skipped.fetch_add(1, Relaxed);
                            return done(
                                Outcome::Skipped {
                                    reason: SkipReason::Exists,
                                },
                                &dst,
                            );
                        }
                        ConflictChoice::ReplaceIfNewer => {
                            if newer(f, &existing) {
                                replace = true;
                            } else {
                                self.progress
                                    .file_end(i, f.size, planned_verify, false, false);
                                tally.skipped.fetch_add(1, Relaxed);
                                return done(
                                    Outcome::Skipped {
                                        reason: SkipReason::Exists,
                                    },
                                    &dst,
                                );
                            }
                        }
                    }
                } else {
                    replace = false;
                }
            }

            let verify = self.verify.load(Relaxed) || moving;
            self.progress
                .file_start(i, f.src.clone(), f.size, planned_verify, verify);
            let req = Req {
                index: i,
                src: &f.src,
                dst: &dst,
                verify,
                keep_meta: opts.keep_meta,
                moving,
                same_volume: same_volume[f.item],
                replace,
            };
            let reason = match copy::copy_file(self, &req) {
                Ok(Done::Copied { verified }) => {
                    self.progress
                        .file_end(i, f.size, planned_verify, true, false);
                    if verified {
                        tally.verified.fetch_add(1, Relaxed);
                    }
                    return done(Outcome::Copied { verified }, &dst);
                }
                Ok(Done::Renamed) => {
                    self.progress
                        .file_end(i, f.size, planned_verify, true, false);
                    return done(Outcome::Renamed, &dst);
                }
                Err(Stop::Cancel) => {
                    self.progress.undo(i);
                    return;
                }
                Err(Stop::Skip) => {
                    self.progress.undo(i);
                    self.progress
                        .file_end(i, f.size, planned_verify, false, false);
                    tally.skipped.fetch_add(1, Relaxed);
                    return done(
                        Outcome::Skipped {
                            reason: SkipReason::User,
                        },
                        &dst,
                    );
                }
                Err(Stop::Collision) => {
                    self.progress.undo(i);
                    replace = false;
                    check_conflict = true;
                    continue;
                }
                Err(Stop::FailFinal(reason)) => reason,
                Err(Stop::Fail(reason)) => {
                    self.progress.undo(i);
                    attempts += 1;
                    let again = match opts.on_error {
                        ErrorPolicy::RetryThenSkip => {
                            let again = reason.worth_retrying() && attempts <= opts.retries;
                            if again {
                                self.sleep(opts.retry_delay);
                            }
                            again && !self.is_cancelled()
                        }
                        ErrorPolicy::SkipNow => false,
                        ErrorPolicy::Ask => {
                            let _one = self.asking_error.lock().unwrap();
                            let failure = Failure {
                                src: f.src.clone(),
                                dst: dst.clone(),
                                reason,
                            };
                            match d.error(&failure) {
                                ErrorAnswer::Retry => true,
                                ErrorAnswer::Skip => false,
                                ErrorAnswer::Cancel => {
                                    self.cancel();
                                    return;
                                }
                            }
                        }
                    };
                    if again {
                        continue;
                    }
                    if self.is_cancelled() {
                        return;
                    }
                    reason
                }
            };
            self.progress.undo(i);
            self.progress
                .file_end(i, f.size, planned_verify, false, true);
            tally.failed.lock().unwrap().push(Failure {
                src: f.src.clone(),
                dst: dst.clone(),
                reason,
            });
            return done(Outcome::Failed { reason }, &dst);
        }
    }

    /// The choice for one existing file: the setting, a "do this for all"
    /// answer, or the user's. `None` means the user cancelled the job.
    fn choose(
        &self,
        f: &FilePlan,
        existing: &fs::Metadata,
        total: usize,
        d: &dyn Delegate,
    ) -> Option<ConflictChoice> {
        if let ConflictPolicy::Always(c) = self.spec.options.on_conflict {
            return Some(c);
        }
        let mut for_all = self.for_all.lock().unwrap();
        if let Some(c) = *for_all {
            return Some(c);
        }
        if self.is_cancelled() {
            return None;
        }
        let src_meta = fs::metadata(&f.src).ok();
        let conflict = Conflict {
            src: FileInfo {
                path: f.src.clone(),
                size: src_meta.as_ref().map(|m| m.len()).unwrap_or(f.size),
                modified: src_meta.and_then(|m| m.modified().ok()),
            },
            dst: FileInfo {
                path: f.dst.clone(),
                size: existing.len(),
                modified: existing.modified().ok(),
            },
            total: total.max(1),
        };
        self.progress.clock_stop();
        let answer = d.conflict(&conflict);
        if !*self.paused.lock().unwrap() {
            self.progress.clock_start();
        }
        match answer {
            ConflictAnswer::Choose { choice, apply_all } => {
                if apply_all {
                    *for_all = Some(choice);
                }
                Some(choice)
            }
            ConflictAnswer::Cancel => {
                self.cancel();
                None
            }
        }
    }

    fn summary(&self, plan: &Plan, tally: &Tally) -> Summary {
        let snap = self.progress.snapshot();
        let active = self.progress.active();
        let bytes_done = self.progress.bytes_copied();
        let secs = active.as_secs_f64();
        Summary {
            mode: self.spec.mode,
            files_total: (plan.files.len() + plan.skipped.len()) as u64,
            bytes_total: plan.bytes,
            files_done: snap.files_done,
            bytes_done,
            skipped: tally.skipped.load(Relaxed),
            verified: tally.verified.load(Relaxed),
            failed: std::mem::take(&mut *tally.failed.lock().unwrap()),
            cancelled: self.is_cancelled(),
            active,
            avg_speed: if secs > 0.0 {
                (bytes_done as f64 / secs) as u64
            } else {
                0
            },
        }
    }
}

fn newer(f: &FilePlan, existing: &fs::Metadata) -> bool {
    let src = fs::metadata(&f.src).and_then(|m| m.modified()).ok();
    let dst = existing.modified().ok();
    match (src, dst) {
        (Some(s), Some(d)) => s > d,
        _ => false,
    }
}

/// The drive or share a path is on. A destination folder that does not exist
/// yet is looked up through the nearest folder above it that does, so moving
/// into a new subfolder still counts as a move on the same drive.
fn volume_key(path: &Path) -> Option<String> {
    let mut p = path;
    loop {
        if p.exists() {
            return platform::volume_key(p);
        }
        p = p.parent()?;
    }
}

/// Whether each item's source and destination are on the same drive, so a
/// move can rename instead of copy, verify and delete.
fn same_volume_flags(plan: &Plan) -> Vec<bool> {
    plan.items
        .iter()
        .map(|it| {
            let parent = it.dst.parent().unwrap_or(&it.dst);
            match volume_key(&it.src) {
                Some(key) => Some(key) == volume_key(parent),
                None => false,
            }
        })
        .collect()
}

/// Creates each item's destination folder, so a job that cannot write there
/// stops before it copies anything.
fn prepare_destinations(plan: &Plan) -> Result<(), StartError> {
    for it in &plan.items {
        let Some(dir) = it.dst.parent() else {
            continue;
        };
        if dir.as_os_str().is_empty() {
            continue;
        }
        fs::create_dir_all(dir).map_err(|e| StartError::BadDestination {
            code: e.raw_os_error().unwrap_or(0),
        })?;
    }
    Ok(())
}

/// The room each destination volume still needs, with a path on that volume
/// to ask about. A move on the same drive only renames, so its files need no
/// new room.
fn need_by_volume(
    plan: &Plan,
    same_volume: &[bool],
    moving: bool,
) -> BTreeMap<String, (PathBuf, u64)> {
    let mut need: BTreeMap<String, (PathBuf, u64)> = BTreeMap::new();
    for f in plan
        .files
        .iter()
        .filter(|f| !f.done && !(moving && same_volume[f.item]))
    {
        let dir = f.dst.parent().unwrap_or(&f.dst);
        let Some(key) = volume_key(dir) else {
            continue; // no volume to ask about; the copy reports its own errors
        };
        need.entry(key).or_insert_with(|| (dir.to_path_buf(), 0)).1 += f.size;
    }
    need
}

/// Asks the user about any destination volume without enough free room.
/// `false` means the job should stop.
fn space_ok(plan: &Plan, same_volume: &[bool], moving: bool, d: &dyn Delegate) -> bool {
    let need = need_by_volume(plan, same_volume, moving);
    loop {
        let short = need.iter().find_map(|(_, (dir, bytes))| {
            let free = platform::available_space(dir)?;
            (*bytes > free).then_some((*bytes, free))
        });
        let Some((bytes, free)) = short else {
            return true;
        };
        match d.space(bytes, free) {
            SpaceAnswer::Retry => continue,
            SpaceAnswer::StartAnyway => return true,
            SpaceAnswer::Cancel => return false,
        }
    }
}

/// How many files to copy at once when the setting does not say: four when
/// every source and destination is on an SSD, one otherwise.
fn auto_parallel(plan: &Plan) -> usize {
    if plan.files.len() < 2 {
        return 1;
    }
    let ssd = |it: &scan::ItemPlan| {
        let dir = it.dst.parent().unwrap_or(&it.dst);
        platform::is_ssd(&it.src) == Some(true) && platform::is_ssd(dir) == Some(true)
    };
    if plan.items.iter().all(ssd) {
        4
    } else {
        1
    }
}

impl Ctx for Job {
    fn checkpoint(&self, index: usize) -> Result<(), Stop> {
        if self.is_cancelled() {
            return Err(Stop::Cancel);
        }
        if self.skips.lock().unwrap().remove(&index) {
            return Err(Stop::Skip);
        }
        let mut p = self.paused.lock().unwrap();
        while *p && !self.is_cancelled() {
            p = self.wake.wait(p).unwrap();
            if self.skips.lock().unwrap().remove(&index) {
                return Err(Stop::Skip);
            }
        }
        if self.is_cancelled() {
            return Err(Stop::Cancel);
        }
        Ok(())
    }

    fn add(&self, index: usize, n: u64) {
        self.progress.add(index, n);
    }

    fn stage(&self, index: usize, stage: Stage) {
        self.progress.stage(index, stage);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{FilePlan, ItemPlan, Plan};

    fn plan(items: Vec<ItemPlan>, files: Vec<FilePlan>) -> Plan {
        Plan {
            items,
            dirs: vec![],
            files,
            skipped: vec![],
            skipped_items: HashSet::new(),
            bytes: 0,
            conflicts: 0,
        }
    }

    fn file(src: PathBuf, dst: PathBuf, size: u64, item: usize) -> FilePlan {
        FilePlan {
            src,
            dst,
            size,
            item,
            done: false,
        }
    }

    #[test]
    fn same_volume_when_the_destination_folder_does_not_exist_yet() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("photos");
        fs::create_dir_all(&src).unwrap();
        let p = plan(
            vec![ItemPlan {
                src: src.clone(),
                dst: t.path().join("new/sub/archive").join("photos"),
            }],
            vec![],
        );
        assert_eq!(same_volume_flags(&p), vec![true]);
    }

    #[test]
    fn space_is_summed_for_every_item_on_a_volume() {
        let t = tempfile::tempdir().unwrap();
        let first = t.path().join("one");
        let second = t.path().join("two");
        fs::create_dir_all(&first).unwrap();
        let p = plan(
            vec![
                ItemPlan {
                    src: first.join("a"),
                    dst: first.join("a"),
                },
                ItemPlan {
                    src: second.join("b"),
                    dst: second.join("b"),
                },
            ],
            vec![
                file(first.join("a/1.txt"), first.join("a/1.txt"), 10, 0),
                file(second.join("b/2.txt"), second.join("b/2.txt"), 32, 1),
            ],
        );
        let need = need_by_volume(&p, &[false, false], false);
        let key = volume_key(t.path()).unwrap();
        assert_eq!(need.len(), 1, "both items are on this drive");
        assert_eq!(need[&key].1, 42);
        assert!(
            need_by_volume(&p, &[true, true], true).is_empty(),
            "a same-drive move needs no new room"
        );
    }
}
