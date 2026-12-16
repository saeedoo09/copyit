//! Live numbers for the UI: one bar for copying and verifying together,
//! speed over the last few seconds, and the files in flight.

use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Scanning,
    Copying,
    Finishing,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Copying,
    Verifying,
}

#[derive(Debug, Clone, Serialize)]
pub struct Current {
    /// Pass this to `Job::skip`.
    pub index: usize,
    pub src: PathBuf,
    pub size: u64,
    pub done: u64,
    pub stage: Stage,
}

/// Everything the progress screen shows, read in one go.
#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    pub phase: Phase,
    pub paused: bool,
    pub files_total: u64,
    pub files_done: u64,
    pub bytes_total: u64,
    pub bytes_copied: u64,
    /// 0..=1, counting copying and verifying as one piece of work.
    pub fraction: f64,
    /// Bytes per second read or written, over the last few seconds.
    pub speed: u64,
    pub eta_secs: Option<u64>,
    pub failed: u64,
    pub current: Vec<Current>,
}

struct Live {
    src: PathBuf,
    size: u64,
    done: u64,
    stage: Stage,
    /// Work this file has added to the bar so far, so a retry can take it back.
    contributed: u64,
    /// Whether this file's size is counted twice (copy + verify) in the total.
    counted_verify: bool,
}

pub struct Progress {
    phase: AtomicU8,
    pub(crate) paused: AtomicBool,
    files_total: AtomicU64,
    files_done: AtomicU64,
    bytes_total: AtomicU64,
    bytes_copied: AtomicU64,
    failed: AtomicU64,
    work_total: AtomicU64,
    work_done: AtomicU64,
    /// Bytes read or written, ever growing, for the speed meter.
    io: AtomicU64,
    live: Mutex<BTreeMap<usize, Live>>,
    meter: Mutex<VecDeque<(Instant, u64)>>,
    active: Mutex<(Duration, Option<Instant>)>,
}

const WINDOW: Duration = Duration::from_secs(3);

impl Progress {
    pub fn new() -> Self {
        Progress {
            phase: AtomicU8::new(0),
            paused: AtomicBool::new(false),
            files_total: AtomicU64::new(0),
            files_done: AtomicU64::new(0),
            bytes_total: AtomicU64::new(0),
            bytes_copied: AtomicU64::new(0),
            failed: AtomicU64::new(0),
            work_total: AtomicU64::new(0),
            work_done: AtomicU64::new(0),
            io: AtomicU64::new(0),
            live: Mutex::new(BTreeMap::new()),
            meter: Mutex::new(VecDeque::new()),
            active: Mutex::new((Duration::ZERO, None)),
        }
    }

    pub fn set_phase(&self, p: Phase) {
        self.phase.store(p as u8, Relaxed);
    }

    fn phase(&self) -> Phase {
        match self.phase.load(Relaxed) {
            0 => Phase::Scanning,
            1 => Phase::Copying,
            2 => Phase::Finishing,
            _ => Phase::Done,
        }
    }

    pub fn scanning(&self, files: u64, bytes: u64) {
        self.files_total.store(files, Relaxed);
        self.bytes_total.store(bytes, Relaxed);
    }

    pub fn planned(&self, files: u64, bytes: u64, verify: bool) {
        self.files_total.store(files, Relaxed);
        self.bytes_total.store(bytes, Relaxed);
        self.work_total
            .store(if verify { bytes * 2 } else { bytes }, Relaxed);
    }

    // The active-time clock runs while copying and stops while paused.
    pub fn clock_start(&self) {
        let mut a = self.active.lock().unwrap();
        if a.1.is_none() {
            a.1 = Some(Instant::now());
        }
    }
    pub fn clock_stop(&self) {
        let mut a = self.active.lock().unwrap();
        if let Some(t) = a.1.take() {
            a.0 += t.elapsed();
        }
    }
    pub fn active(&self) -> Duration {
        let a = self.active.lock().unwrap();
        a.0 + a.1.map(|t| t.elapsed()).unwrap_or_default()
    }

    /// A file starts (or starts again). `planned_verify` is how the total was
    /// counted; `verify` is what will happen now that the user may have
    /// flipped the switch.
    pub fn file_start(
        &self,
        index: usize,
        src: PathBuf,
        size: u64,
        planned_verify: bool,
        verify: bool,
    ) {
        let mut live = self.live.lock().unwrap();
        let counted = match live.get(&index) {
            Some(l) => l.counted_verify,
            None => planned_verify,
        };
        if counted != verify {
            if verify {
                self.work_total.fetch_add(size, Relaxed);
            } else {
                self.work_total.fetch_sub(size, Relaxed);
            }
        }
        let contributed = live.get(&index).map(|l| l.contributed).unwrap_or(0);
        live.insert(
            index,
            Live {
                src,
                size,
                done: 0,
                stage: Stage::Copying,
                contributed,
                counted_verify: verify,
            },
        );
    }

    pub fn stage(&self, index: usize, stage: Stage) {
        if let Some(l) = self.live.lock().unwrap().get_mut(&index) {
            l.stage = stage;
            l.done = 0;
        }
    }

    pub fn add(&self, index: usize, n: u64) {
        self.io.fetch_add(n, Relaxed);
        self.work_done.fetch_add(n, Relaxed);
        if let Some(l) = self.live.lock().unwrap().get_mut(&index) {
            l.done += n;
            l.contributed += n;
            if l.stage == Stage::Copying {
                self.bytes_copied.fetch_add(n, Relaxed);
            }
        }
    }

    /// Takes back what a failed attempt added, before it is tried again.
    pub fn undo(&self, index: usize) {
        if let Some(l) = self.live.lock().unwrap().get_mut(&index) {
            self.work_done.fetch_sub(l.contributed, Relaxed);
            let copied = l.contributed.min(l.size);
            self.bytes_copied.fetch_sub(copied, Relaxed);
            l.contributed = 0;
            l.done = 0;
        }
    }

    /// The file is finished, whatever happened: its share of the bar is
    /// filled so the bar always reaches the end.
    pub fn file_end(
        &self,
        index: usize,
        size: u64,
        planned_verify: bool,
        copied: bool,
        failed: bool,
    ) {
        let l = self.live.lock().unwrap().remove(&index);
        let (contributed, counted) = match &l {
            Some(l) => (l.contributed, l.counted_verify),
            None => (0, planned_verify),
        };
        let share = if counted { size * 2 } else { size };
        if share > contributed {
            self.work_done.fetch_add(share - contributed, Relaxed);
        }
        if copied {
            self.files_done.fetch_add(1, Relaxed);
            // A rename moves the bytes without copying them.
            let already = l.map(|l| l.contributed.min(l.size)).unwrap_or(0);
            self.bytes_copied
                .fetch_add(size - already.min(size), Relaxed);
        }
        if failed {
            self.failed.fetch_add(1, Relaxed);
        }
    }

    pub fn bytes_copied(&self) -> u64 {
        self.bytes_copied.load(Relaxed)
    }

    pub fn snapshot(&self) -> Snapshot {
        let paused = self.paused.load(Relaxed);
        let io = self.io.load(Relaxed);
        let now = Instant::now();
        let speed = {
            let mut m = self.meter.lock().unwrap();
            if !paused {
                m.push_back((now, io));
            }
            while m.len() > 2 && now.duration_since(m[0].0) > WINDOW {
                m.pop_front();
            }
            match (m.front(), m.back()) {
                (Some(a), Some(b)) if b.0 > a.0 && !paused => {
                    let secs = b.0.duration_since(a.0).as_secs_f64();
                    ((b.1 - a.1) as f64 / secs) as u64
                }
                _ => 0,
            }
        };
        let total = self.work_total.load(Relaxed);
        let done = self.work_done.load(Relaxed).min(total);
        let fraction = if total == 0 {
            if self.phase() == Phase::Done {
                1.0
            } else {
                0.0
            }
        } else {
            done as f64 / total as f64
        };
        let eta_secs = (speed > 0 && !paused).then(|| (total - done) / speed);
        let current = self
            .live
            .lock()
            .unwrap()
            .iter()
            .map(|(&index, l)| Current {
                index,
                src: l.src.clone(),
                size: l.size,
                done: l.done,
                stage: l.stage,
            })
            .collect();
        Snapshot {
            phase: self.phase(),
            paused,
            files_total: self.files_total.load(Relaxed),
            files_done: self.files_done.load(Relaxed),
            bytes_total: self.bytes_total.load(Relaxed),
            bytes_copied: self.bytes_copied.load(Relaxed),
            fraction,
            speed,
            eta_secs,
            failed: self.failed.load(Relaxed),
            current,
        }
    }
}
