//! copyIT's copy engine.
//!
//! A job is a list of sources, each with the exact path it should end up at,
//! plus a mode (copy or move) and options. [`Job::run`] scans the sources,
//! checks free space, and copies every file through a hidden partial file,
//! hashing it with BLAKE3 on the way and, when asked, reading the copy back
//! from disk to compare. The UI follows along with [`Job::snapshot`] and
//! answers questions (file exists, failure, low space) through [`Delegate`].

mod copy;
pub mod error;
mod job;
pub mod naming;
pub mod platform;
mod progress;
mod scan;

pub use error::{FailKind, StartError};
pub use job::Job;
pub use progress::{Current, Phase, Snapshot, Stage};

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Copy,
    Move,
}

/// What to do with a file whose name is already taken in the destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictChoice {
    ReplaceIfNewer,
    Replace,
    Skip,
    KeepBoth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    Ask,
    Always(ConflictChoice),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorPolicy {
    /// Try again a few times, then skip it and list it at the end.
    RetryThenSkip,
    /// Skip it at once and list it at the end.
    SkipNow,
    /// Stop and ask: retry, skip or cancel.
    Ask,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Options {
    pub verify: bool,
    pub keep_meta: bool,
    pub on_conflict: ConflictPolicy,
    pub on_error: ErrorPolicy,
    pub retries: u32,
    pub retry_delay: Duration,
    /// Files copied at the same time. `None` picks 4 when both drives are
    /// SSDs and 1 otherwise.
    pub parallel: Option<usize>,
    /// The word used for copies made in the same folder ("Copy", "نسخة").
    pub copy_word: String,
    pub check_space: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            verify: true,
            keep_meta: true,
            on_conflict: ConflictPolicy::Ask,
            on_error: ErrorPolicy::RetryThenSkip,
            retries: 3,
            retry_delay: Duration::from_secs(1),
            parallel: None,
            copy_word: "Copy".into(),
            check_space: true,
        }
    }
}

/// One thing to copy and the exact path it should have afterwards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub src: PathBuf,
    pub dst: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobSpec {
    pub items: Vec<Item>,
    pub mode: Mode,
    pub options: Options,
    /// Source files already finished by an earlier run of this job (resume).
    #[serde(default)]
    pub done: HashSet<PathBuf>,
}

impl JobSpec {
    /// The usual case: everything goes into one folder.
    pub fn into_folder(
        sources: &[PathBuf],
        dest_dir: &std::path::Path,
        mode: Mode,
        options: Options,
    ) -> JobSpec {
        let items = sources
            .iter()
            .filter_map(|s| {
                let abs = std::path::absolute(s).ok()?;
                let name = abs.file_name()?.to_owned();
                Some(Item {
                    dst: dest_dir.join(name),
                    src: abs,
                })
            })
            .collect();
        JobSpec {
            items,
            mode,
            options,
            done: HashSet::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FileInfo {
    pub path: PathBuf,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// A file that already exists in the destination.
#[derive(Debug, Clone, Serialize)]
pub struct Conflict {
    pub src: FileInfo,
    pub dst: FileInfo,
    /// How many files in the whole job have this problem.
    pub total: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum ConflictAnswer {
    Choose {
        choice: ConflictChoice,
        apply_all: bool,
    },
    Cancel,
}

#[derive(Debug, Clone, Serialize)]
pub struct Failure {
    pub src: PathBuf,
    pub dst: PathBuf,
    pub reason: FailKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorAnswer {
    Retry,
    Skip,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceAnswer {
    Retry,
    StartAnyway,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SkipReason {
    /// "Skip" was chosen for an existing file, or it was not newer.
    Exists,
    /// The Skip button.
    User,
    /// Finished by an earlier run of a resumed job.
    AlreadyDone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    Copied {
        verified: bool,
    },
    /// Moved by renaming on the same drive: no data was copied.
    Renamed,
    Skipped {
        reason: SkipReason,
    },
    Failed {
        reason: FailKind,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Scanning {
        files: u64,
        bytes: u64,
    },
    Planned {
        files: u64,
        bytes: u64,
        conflicts: usize,
    },
    FileDone {
        src: PathBuf,
        dst: PathBuf,
        size: u64,
        outcome: Outcome,
    },
}

/// How the job went.
#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub mode: Mode,
    pub files_total: u64,
    pub bytes_total: u64,
    /// Files now in the destination (copied, moved or renamed).
    pub files_done: u64,
    pub bytes_done: u64,
    pub skipped: u64,
    pub verified: u64,
    pub failed: Vec<Failure>,
    pub cancelled: bool,
    /// Time spent working, without pauses.
    pub active: Duration,
    pub avg_speed: u64,
}

/// The UI's side of a job: it hears events and answers questions. The
/// question methods block the copying thread until there is an answer.
pub trait Delegate: Send + Sync {
    fn event(&self, _event: Event) {}
    fn conflict(&self, conflict: &Conflict) -> ConflictAnswer;
    fn error(&self, failure: &Failure) -> ErrorAnswer;
    fn space(&self, need: u64, free: u64) -> SpaceAnswer;
}
