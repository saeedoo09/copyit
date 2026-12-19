//! Copy jobs as the app sees them: one window each, waiting for a drive,
//! running on their own thread, asking the UI questions, and leaving a
//! journal behind so an interrupted job can be resumed.

use crate::history::{self, FailedFile};
use crate::i18n::{self, Lang};
use crate::{platform, App};
use copyit_core::{
    Conflict, ConflictAnswer, Delegate, ErrorAnswer, Event, Failure, Item, Job, JobSpec, Mode,
    Outcome, Snapshot, SpaceAnswer, StartError, Summary,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager, UserAttentionType};
use tauri_plugin_notification::NotificationExt;

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Sources are known; the user picks a destination (and copy or move).
    Confirm,
    /// Pasting after Ctrl+X: the user picks move or copy.
    Cut,
    /// Another job is using the same drive.
    Waiting,
    Running,
    Done,
    /// The job could not start (e.g. a folder into itself).
    Error,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Question {
    Conflict { conflict: Conflict },
    Error { failure: Failure },
    Space { need: u64, free: u64, drive: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub src: String,
    pub dst: String,
    pub size: u64,
    pub outcome: Outcome,
}

struct State {
    stage: Stage,
    mode: Mode,
    sources: Vec<PathBuf>,
    dest: Option<PathBuf>,
    job: Option<Arc<Job>>,
    recent: VecDeque<Row>,
    failed: Vec<FailedFile>,
    question: Option<(u64, Question)>,
    answer: Option<Value>,
    summary: Option<history::Entry>,
    start_error: Option<StartError>,
    when_done: String,
    verify: bool,
    shutdown_at: Option<u64>,
    /// A worker has been started for this entry and has not cleaned up yet.
    active: bool,
}

impl State {
    /// Validates a launch request and moves the entry to `Waiting` atomically.
    /// Any second launch on the same entry is rejected here.
    fn begin(&mut self, from: LaunchFrom) -> Result<(), String> {
        if self.active {
            return Err("this job is already running".into());
        }
        let allowed = match from {
            LaunchFrom::New => self.stage == Stage::Waiting,
            LaunchFrom::Start => matches!(self.stage, Stage::Confirm | Stage::Cut),
            LaunchFrom::Retry => self.stage == Stage::Done && !self.failed.is_empty(),
        };
        if !allowed {
            return Err(match from {
                LaunchFrom::New => "this job has already been started".into(),
                LaunchFrom::Start => "the job can only start from the confirm or cut step".into(),
                LaunchFrom::Retry => "retry needs a finished job with failed files".into(),
            });
        }
        self.stage = Stage::Waiting;
        self.active = true;
        Ok(())
    }
}

pub struct Entry {
    pub id: u64,
    created: Instant,
    state: Mutex<State>,
    cv: Condvar,
    cancel: AtomicBool,
    qseq: AtomicU64,
}

impl Entry {
    pub fn label(&self) -> String {
        format!("job-{}", self.id)
    }
}

/// What the job window polls for.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Poll {
    id: u64,
    stage: Stage,
    pub mode: Mode,
    pub sources: Vec<String>,
    dest: Option<String>,
    snapshot: Option<Snapshot>,
    recent: Vec<Row>,
    failed: Vec<FailedFile>,
    question: Option<(u64, Question)>,
    summary: Option<history::Entry>,
    start_error: Option<StartError>,
    when_done: String,
    verify: bool,
    shutdown_at: Option<u64>,
}

/// Where a launch request comes from; each has its own allowed stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchFrom {
    /// A fresh entry created for a job that starts at once.
    New,
    /// The Start button in a Confirm or Cut window.
    Start,
    /// Retry in a Done window that has failed files.
    Retry,
}

/// One running job per drive at a time, when the setting is on.
#[derive(Default)]
struct Drives {
    busy: Mutex<HashSet<String>>,
    cv: Condvar,
}

impl Drives {
    fn acquire(&self, keys: &[String], cancelled: &dyn Fn() -> bool) -> bool {
        let mut busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if cancelled() {
                return false;
            }
            if keys.iter().all(|k| !busy.contains(k)) {
                busy.extend(keys.iter().cloned());
                return true;
            }
            busy = self
                .cv
                .wait_timeout(busy, Duration::from_millis(300))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
    fn release(&self, keys: &[String]) {
        let mut busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        for k in keys {
            busy.remove(k);
        }
        self.cv.notify_all();
    }
}

const UPDATE_BUSY: &str = "an update is being installed; try again after copyIT restarts";

#[derive(Default)]
pub struct Jobs {
    next: AtomicU64,
    map: Mutex<Vec<Arc<Entry>>>,
    drives: Drives,
    running: AtomicUsize,
    update_pending: AtomicBool,
    gate: Mutex<()>,
}

impl Jobs {
    /// Refuses launches while the updater owns the app.
    pub fn ensure_launchable(&self) -> Result<(), String> {
        if self.update_pending() {
            return Err(UPDATE_BUSY.into());
        }
        Ok(())
    }

    pub fn update_pending(&self) -> bool {
        self.update_pending.load(SeqCst)
    }

    fn begin_launch(&self, entry: &Entry, from: LaunchFrom) -> Result<(), String> {
        let _gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        self.ensure_launchable()?;
        entry
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .begin(from)
    }

    /// Atomically claims the updater gate if every job entry is terminal.
    pub fn begin_update(&self) -> bool {
        let _gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        if self.update_pending.load(SeqCst) {
            return false;
        }
        let map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        let busy = map.iter().any(|e| {
            let st = e.state.lock().unwrap_or_else(|e| e.into_inner());
            matches!(
                st.stage,
                Stage::Confirm | Stage::Cut | Stage::Waiting | Stage::Running
            )
        });
        if busy {
            return false;
        }
        self.update_pending.store(true, SeqCst);
        true
    }

    /// Releases the updater gate if the update failed or was cancelled.
    pub fn release_update(&self) {
        let _gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        self.update_pending.store(false, SeqCst);
    }
    pub fn get(&self, id: u64) -> Option<Arc<Entry>> {
        self.map
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|e| e.id == id)
            .cloned()
    }

    pub fn create(
        &self,
        stage: Stage,
        mode: Mode,
        sources: Vec<PathBuf>,
        dest: Option<PathBuf>,
        s: &crate::settings::Settings,
    ) -> Arc<Entry> {
        let id = now_secs() * 1000 + self.next.fetch_add(1, Relaxed) % 1000;
        let e = Arc::new(Entry {
            id,
            created: Instant::now(),
            state: Mutex::new(State {
                stage,
                mode,
                sources,
                dest,
                job: None,
                recent: VecDeque::new(),
                failed: vec![],
                question: None,
                answer: None,
                summary: None,
                start_error: None,
                when_done: s.when_done.clone(),
                verify: s.verify,
                shutdown_at: None,
                active: false,
            }),
            cv: Condvar::new(),
            cancel: AtomicBool::new(false),
            qseq: AtomicU64::new(0),
        });
        self.map
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(e.clone());
        e
    }

    /// Explorer starts copyIT once per selected file for "Copy to…"; the
    /// files that arrive within a moment join the window already open.
    pub fn join_recent_confirm(
        &self,
        app: &AppHandle,
        mode: Mode,
        sources: &[PathBuf],
    ) -> Option<Arc<Entry>> {
        let map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        let e = map.iter().rev().find(|e| {
            e.created.elapsed() < Duration::from_millis(1500)
                && app.get_webview_window(&e.label()).is_some()
        })?;
        let mut st = e.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.stage != Stage::Confirm || st.mode != mode {
            return None;
        }
        for s in sources {
            if !st.sources.contains(s) {
                st.sources.push(s.clone());
            }
        }
        drop(st);
        Some(e.clone())
    }

    pub fn remove(&self, id: u64) {
        self.map
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|e| e.id != id);
    }
}

pub fn poll(e: &Entry) -> Poll {
    let st = e.state.lock().unwrap_or_else(|e| e.into_inner());
    Poll {
        id: e.id,
        stage: st.stage,
        mode: st.mode,
        sources: st
            .sources
            .iter()
            .map(|p| p.to_string_lossy().into())
            .collect(),
        dest: st.dest.as_ref().map(|p| p.to_string_lossy().into()),
        snapshot: st.job.as_ref().map(|j| j.snapshot()),
        recent: st.recent.iter().cloned().collect(),
        failed: st.failed.clone(),
        question: st.question.clone(),
        summary: st.summary.clone(),
        start_error: st.start_error.clone(),
        when_done: st.when_done.clone(),
        verify: st.verify,
        shutdown_at: st.shutdown_at,
    }
}

pub fn job_of(e: &Entry) -> Option<Arc<Job>> {
    e.state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .job
        .clone()
}

pub fn set_when_done(e: &Entry, v: String) {
    e.state.lock().unwrap_or_else(|e| e.into_inner()).when_done = v;
}

/// Cancels a pending shutdown from the UI and stops its countdown.
pub fn abort_shutdown(e: &Entry) {
    let mut st = e.state.lock().unwrap_or_else(|e| e.into_inner());
    st.when_done = "nothing".into();
    st.shutdown_at = None;
}

pub fn set_verify(e: &Entry, on: bool) {
    let mut st = e.state.lock().unwrap_or_else(|e| e.into_inner());
    st.verify = on;
    if let Some(j) = &st.job {
        j.set_verify(on);
    }
}

/// The UI's answer to the open question with number `seq`.
pub fn answer(e: &Entry, seq: u64, value: Value) {
    let mut st = e.state.lock().unwrap_or_else(|e| e.into_inner());
    if st.question.as_ref().map(|q| q.0) == Some(seq) {
        st.answer = Some(value);
        e.cv.notify_all();
    }
}

pub fn cancel(e: &Entry) {
    e.cancel.store(true, Relaxed);
    let mut st = e.state.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(j) = &st.job {
        j.cancel();
    }
    if st.question.is_some() {
        st.answer = Some(Value::Null); // every question reads Null as cancel
    }
    e.cv.notify_all();
}

// ------------------------------------------------------------------ journal

/// `jobs/<id>.json` holds the job; `jobs/<id>.done` gets one line per
/// finished source file. Both go when the job ends; if they are still there
/// at the next start, the job was interrupted.
struct Journal {
    dir: PathBuf,
    id: u64,
    done: Mutex<Option<File>>,
}

#[derive(Serialize, Deserialize)]
pub struct Saved {
    pub id: u64,
    pub started: u64,
    pub spec: JobSpec,
    pub dest: String,
    pub files_total: u64,
    pub bytes_total: u64,
}

impl Journal {
    fn create(dir: &Path, saved: &Saved) -> Journal {
        let dir = dir.join("jobs");
        let _ = fs::create_dir_all(&dir);
        if let Ok(b) = serde_json::to_vec(saved) {
            let _ = write_atomic(&dir.join(format!("{}.json", saved.id)), &b);
        }
        let done = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(format!("{}.done", saved.id)))
            .ok();
        Journal {
            dir,
            id: saved.id,
            done: Mutex::new(done),
        }
    }
    fn update(&self, saved: &Saved) {
        if let Ok(b) = serde_json::to_vec(saved) {
            let _ = write_atomic(&self.dir.join(format!("{}.json", self.id)), &b);
        }
    }
    fn done(&self, src: &Path) {
        let mut done = self.done.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(f) = done.as_mut() {
            if writeln!(f, "{}", src.to_string_lossy()).is_ok() {
                let _ = f.sync_data();
            }
        }
    }
    fn remove(&self) {
        let _ = self.done.lock().unwrap_or_else(|e| e.into_inner()).take();
        let _ = fs::remove_file(self.dir.join(format!("{}.json", self.id)));
        let _ = fs::remove_file(self.dir.join(format!("{}.done", self.id)));
    }
}

/// Writes through a temp file in the same folder, syncs it, then replaces
/// the real file with an atomic rename.
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    let write = || -> io::Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()
    };
    if let Err(e) = write() {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Keeps an unreadable journal beside the real ones instead of deleting it.
fn quarantine(path: &Path) {
    let mut target = path.with_extension("json.corrupt");
    let mut n = 1u32;
    while target.exists() {
        target = path.with_extension(format!("json.corrupt.{n}"));
        n += 1;
    }
    let _ = fs::rename(path, target);
}

/// Interrupted jobs, with how far each got.
pub fn interrupted(data: &Path) -> Vec<(Saved, u64)> {
    let dir = data.join("jobs");
    let Ok(rd) = fs::read_dir(&dir) else {
        return vec![];
    };
    let mut out = vec![];
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let Some(bytes) = fs::read(&p).ok() else {
            continue;
        };
        let Some(mut saved) = serde_json::from_slice::<Saved>(&bytes).ok() else {
            quarantine(&p);
            continue;
        };
        if let Ok(f) = File::open(p.with_extension("done")) {
            for line in BufReader::new(f).lines().map_while(Result::ok) {
                if !line.is_empty() {
                    saved.spec.done.insert(PathBuf::from(line));
                }
            }
        }
        let done = saved.spec.done.len() as u64;
        out.push((saved, done));
    }
    out.sort_by_key(|(s, _)| s.started);
    out
}

pub fn discard(data: &Path, id: u64) {
    let dir = data.join("jobs");
    let json = dir.join(format!("{id}.json"));
    if let Some(saved) = fs::read(&json)
        .ok()
        .and_then(|b| serde_json::from_slice::<Saved>(&b).ok())
    {
        clean_partials(&saved.spec.items);
    }
    let _ = fs::remove_file(json);
    let _ = fs::remove_file(dir.join(format!("{id}.done")));
}

/// Deletes the hidden partial files a plan could have left behind.
/// Missing files are expected and ignored.
fn clean_partials(items: &[Item]) {
    for it in items {
        remove_partial(&it.src, &it.dst);
    }
}

fn remove_partial(src: &Path, dst: &Path) {
    let _ = fs::remove_file(copyit_core::naming::partial_path(src, dst));
}

// ------------------------------------------------------------------ running

struct Asker {
    app: AppHandle,
    entry: Arc<Entry>,
    journal: Arc<Journal>,
}

impl Asker {
    fn lang(&self) -> Lang {
        Lang::resolve(&self.app.state::<App>().settings().lang)
    }

    fn ask(&self, q: Question) -> Value {
        let seq = self.entry.qseq.fetch_add(1, Relaxed) + 1;
        {
            let mut st = self.entry.state.lock().unwrap_or_else(|e| e.into_inner());
            st.answer = None;
            st.question = Some((seq, q));
        }
        self.alert(i18n::needs_decision(self.lang()), None);
        let mut st = self.entry.state.lock().unwrap_or_else(|e| e.into_inner());
        while st.answer.is_none() && !self.entry.cancel.load(Relaxed) {
            st = self.entry.cv.wait(st).unwrap_or_else(|e| e.into_inner());
        }
        st.question = None;
        st.answer.take().unwrap_or(Value::Null)
    }

    /// Flashes the taskbar button and, if the window is not in front, shows
    /// a Windows notification.
    fn alert(&self, title: &str, body: Option<&str>) {
        let Some(w) = self.app.get_webview_window(&self.entry.label()) else {
            return;
        };
        if w.is_focused().unwrap_or(false) {
            return;
        }
        let _ = w.request_user_attention(Some(UserAttentionType::Critical));
        if self.app.state::<App>().settings().notifications {
            let mut n = self.app.notification().builder().title(title);
            if let Some(b) = body {
                n = n.body(b);
            }
            let _ = n.show();
        }
    }
}

impl Delegate for Asker {
    fn event(&self, ev: Event) {
        let Event::FileDone {
            src,
            dst,
            size,
            outcome,
        } = ev
        else {
            return;
        };
        match outcome {
            Outcome::Copied { .. } | Outcome::Renamed | Outcome::Skipped { .. } => {
                self.journal.done(&src)
            }
            Outcome::Failed { .. } => {}
        }
        let mut st = self.entry.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Outcome::Failed { reason } = outcome {
            st.failed.push(FailedFile {
                src: src.to_string_lossy().into(),
                dst: dst.to_string_lossy().into(),
                reason,
            });
        }
        st.recent.push_back(Row {
            src: src.to_string_lossy().into(),
            dst: dst.to_string_lossy().into(),
            size,
            outcome,
        });
        while st.recent.len() > 40 {
            st.recent.pop_front();
        }
    }

    fn conflict(&self, conflict: &Conflict) -> ConflictAnswer {
        let v = self.ask(Question::Conflict {
            conflict: conflict.clone(),
        });
        serde_json::from_value(v).unwrap_or(ConflictAnswer::Cancel)
    }

    fn error(&self, failure: &Failure) -> ErrorAnswer {
        let v = self.ask(Question::Error {
            failure: failure.clone(),
        });
        serde_json::from_value(v).unwrap_or(ErrorAnswer::Cancel)
    }

    fn space(&self, need: u64, free: u64) -> SpaceAnswer {
        let drive = {
            let st = self.entry.state.lock().unwrap_or_else(|e| e.into_inner());
            st.dest
                .as_ref()
                .and_then(|d| copyit_core::platform::volume_key(d))
                .unwrap_or_default()
        };
        let v = self.ask(Question::Space { need, free, drive });
        serde_json::from_value(v).unwrap_or(SpaceAnswer::Cancel)
    }
}

fn volumes(spec: &JobSpec) -> Vec<String> {
    let mut keys: Vec<String> = spec
        .items
        .iter()
        .flat_map(|it| {
            [
                copyit_core::platform::volume_key(&it.src),
                copyit_core::platform::volume_key(&it.dst),
            ]
        })
        .flatten()
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

/// Builds the job's items for "everything into this folder".
pub fn spec_for(app: &AppHandle, sources: &[PathBuf], dest: &Path, mode: Mode) -> JobSpec {
    let s = app.state::<App>().settings();
    let word = i18n::copy_word(Lang::resolve(&s.lang));
    JobSpec::into_folder(sources, dest, mode, s.options(word))
}

/// Starts (or restarts, for Retry) the entry's job on its own thread.
pub fn launch(
    app: &AppHandle,
    entry: Arc<Entry>,
    mut spec: JobSpec,
    resumed_from: Option<(u64, u64)>,
    from: LaunchFrom,
) -> Result<(), String> {
    let app = app.clone();
    {
        app.state::<App>().jobs.begin_launch(&entry, from)?;
        let mut st = entry.state.lock().unwrap_or_else(|e| e.into_inner());
        spec.options.verify = st.verify;
        st.mode = spec.mode;
        st.summary = None;
        st.start_error = None;
        st.failed.clear();
        st.recent.clear();
        st.job = None;
        st.shutdown_at = None;
        st.answer = None;
        st.question = None;
        if st.dest.is_none() {
            st.dest = spec
                .items
                .first()
                .and_then(|i| i.dst.parent())
                .map(Path::to_path_buf);
        }
        st.sources = spec.items.iter().map(|i| i.src.clone()).collect();
    }
    entry.cancel.store(false, Relaxed);

    let spawn_entry = entry.clone();
    let spawned = std::thread::Builder::new().spawn(move || {
        let state = app.state::<App>();
        let jobs = &state.jobs;
        let mut guard = Cleanup {
            jobs,
            entry: &entry,
            keys: vec![],
            acquired: false,
            counted: false,
            awake: false,
            journal: None,
            finished: false,
        };
        let settings = state.settings();
        guard.keys = if settings.queue_per_drive {
            volumes(&spec)
        } else {
            vec![]
        };
        let cancelled = || entry.cancel.load(Relaxed);
        if !jobs.drives.acquire(&guard.keys, &cancelled) {
            let summary = empty_summary(&entry, &spec);
            let mut st = entry.state.lock().unwrap_or_else(|e| e.into_inner());
            st.stage = Stage::Done;
            st.summary = Some(summary);
            return;
        }
        guard.acquired = true;

        let (id, started) = resumed_from.unwrap_or((entry.id, now_secs()));
        let job = Arc::new(Job::new(spec.clone()));
        {
            let mut st = entry.state.lock().unwrap_or_else(|e| e.into_inner());
            st.job = Some(job.clone());
            st.stage = Stage::Running;
        }
        if cancelled() {
            job.cancel();
        }
        let previous = jobs.running.fetch_add(1, Relaxed);
        guard.counted = true;
        if previous == 0 {
            platform::set_run_once(true);
        }
        guard.awake = true;
        platform::keep_awake(true);
        let dest = entry
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dest
            .clone()
            .unwrap_or_default();
        let mut saved = Saved {
            id,
            started,
            spec: spec.clone(),
            dest: dest.to_string_lossy().into(),
            files_total: 0,
            bytes_total: 0,
        };
        let journal = Arc::new(Journal::create(&state.data_dir, &saved));
        guard.journal = Some(journal.clone());
        let asker = Asker {
            app: app.clone(),
            entry: entry.clone(),
            journal,
        };

        let mut noted = false;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            std::thread::scope(|s| {
                let worker = s.spawn(|| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job.run(&asker)))
                });
                // Record the totals once they are known, for the resume prompt.
                while !worker.is_finished() {
                    std::thread::sleep(Duration::from_millis(200));
                    let snap = job.snapshot();
                    if !noted && snap.phase != copyit_core::Phase::Scanning {
                        saved.files_total = snap.files_total;
                        saved.bytes_total = snap.bytes_total;
                        asker.journal.update(&saved);
                        noted = true;
                    }
                }
                match worker.join() {
                    Ok(Ok(Ok(summary))) => RunOutcome::Finished(summary),
                    Ok(Ok(Err(e))) => RunOutcome::StartError(e),
                    Ok(Err(_)) | Err(_) => RunOutcome::Panicked,
                }
            })
        }))
        .unwrap_or(RunOutcome::Panicked);

        guard.finished = true;
        drop(guard);
        clean_entry_partials(&entry, &spec.items);
        match result {
            RunOutcome::Finished(summary) => finish(&app, &entry, &spec, started, summary, &dest),
            RunOutcome::StartError(e) => set_start_error(&entry, Some(e)),
            RunOutcome::Panicked => set_start_error(&entry, None),
        }
    });
    if let Err(e) = spawned {
        let mut st = spawn_entry.state.lock().unwrap_or_else(|e| e.into_inner());
        st.stage = Stage::Error;
        st.active = false;
        return Err(format!("could not start the job thread: {e}"));
    }
    Ok(())
}

enum RunOutcome {
    Finished(Summary),
    StartError(StartError),
    Panicked,
}

/// Cleans up everything a worker could have held, even while unwinding.
struct Cleanup<'a> {
    jobs: &'a Jobs,
    entry: &'a Entry,
    keys: Vec<String>,
    acquired: bool,
    counted: bool,
    awake: bool,
    journal: Option<Arc<Journal>>,
    finished: bool,
}

impl Drop for Cleanup<'_> {
    fn drop(&mut self) {
        if self.awake {
            platform::keep_awake(false);
        }
        if self.acquired {
            self.jobs.drives.release(&self.keys);
        }
        if let Some(j) = &self.journal {
            j.remove();
        }
        if self.counted && self.jobs.running.fetch_sub(1, Relaxed) == 1 {
            platform::set_run_once(false);
        }
        let mut st = self.entry.state.lock().unwrap_or_else(|e| e.into_inner());
        if !self.finished && matches!(st.stage, Stage::Waiting | Stage::Running) {
            st.stage = Stage::Error;
        }
        st.active = false;
    }
}

fn set_start_error(entry: &Entry, error: Option<StartError>) {
    let mut st = entry.state.lock().unwrap_or_else(|e| e.into_inner());
    st.stage = Stage::Error;
    st.start_error = error;
}

fn clean_entry_partials(entry: &Entry, items: &[Item]) {
    clean_partials(items);
    let st = entry.state.lock().unwrap_or_else(|e| e.into_inner());
    for row in &st.recent {
        remove_partial(Path::new(&row.src), Path::new(&row.dst));
    }
    for f in &st.failed {
        remove_partial(Path::new(&f.src), Path::new(&f.dst));
    }
}

fn empty_summary(entry: &Entry, spec: &JobSpec) -> history::Entry {
    let st = entry.state.lock().unwrap_or_else(|e| e.into_inner());
    history::Entry {
        id: entry.id,
        started: now_secs(),
        finished: now_secs(),
        mode: spec.mode,
        items: spec.items.clone(),
        dest: st
            .dest
            .as_ref()
            .map(|d| d.to_string_lossy().into())
            .unwrap_or_default(),
        status: "cancelled".into(),
        files_total: 0,
        files_done: 0,
        bytes_total: 0,
        bytes_done: 0,
        verified: 0,
        skipped: 0,
        active_secs: 0,
        avg_speed: 0,
        failed: vec![],
    }
}

fn finish(
    app: &AppHandle,
    entry: &Arc<Entry>,
    spec: &JobSpec,
    started: u64,
    s: Summary,
    dest: &Path,
) {
    let state = app.state::<App>();
    let failed: Vec<FailedFile> = s
        .failed
        .iter()
        .map(|f| FailedFile {
            src: f.src.to_string_lossy().into(),
            dst: f.dst.to_string_lossy().into(),
            reason: f.reason,
        })
        .collect();
    let status = if s.cancelled {
        "cancelled"
    } else if !failed.is_empty() {
        "errors"
    } else {
        "finished"
    };
    let h = history::Entry {
        id: entry.id,
        started,
        finished: now_secs(),
        mode: spec.mode,
        items: spec.items.clone(),
        dest: dest.to_string_lossy().into(),
        status: status.into(),
        files_total: s.files_total,
        files_done: s.files_done,
        bytes_total: s.bytes_total,
        bytes_done: s.bytes_done,
        verified: s.verified,
        skipped: s.skipped,
        active_secs: s.active.as_secs(),
        avg_speed: s.avg_speed,
        failed: failed.clone(),
    };
    state.history.add(h.clone());

    let settings = state.settings();
    let (when_done, start_error) = {
        let mut st = entry.state.lock().unwrap_or_else(|e| e.into_inner());
        st.failed = failed.clone();
        st.summary = Some(h);
        st.stage = Stage::Done;
        (st.when_done.clone(), st.start_error.is_some())
    };
    if settings.sound {
        platform::play_sound(failed.is_empty() && !s.cancelled);
    }
    let lang = Lang::resolve(&settings.lang);
    let (title, body) = i18n::finished(
        lang,
        spec.mode == Mode::Move,
        s.cancelled,
        failed.len() as u64,
        s.files_done,
        &dest.to_string_lossy(),
    );
    let asker_like = AlertOnly {
        app: app.clone(),
        label: entry.label(),
    };
    asker_like.alert(&title, &body);

    if shutdown_after(&when_done, s.cancelled, start_error, failed.len()) {
        match platform::shutdown(true) {
            Ok(()) => {
                entry
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .shutdown_at = Some(now_secs() + 60);
            }
            Err(e) => eprintln!("{e}"),
        }
    }
}

/// A finished job shuts the PC down only when the user asked for it and
/// nothing went wrong: a cancel, a start error or failed files keep it on.
fn shutdown_after(when_done: &str, cancelled: bool, start_error: bool, failed: usize) -> bool {
    when_done == "shutdown" && !cancelled && !start_error && failed == 0
}

struct AlertOnly {
    app: AppHandle,
    label: String,
}

impl AlertOnly {
    fn alert(&self, title: &str, body: &str) {
        let Some(w) = self.app.get_webview_window(&self.label) else {
            return;
        };
        if w.is_focused().unwrap_or(false) {
            return;
        }
        let _ = w.request_user_attention(Some(UserAttentionType::Informational));
        if self.app.state::<App>().settings().notifications {
            let _ = self
                .app
                .notification()
                .builder()
                .title(title)
                .body(body)
                .show();
        }
    }
}

/// The failed files of a finished job, as a new job's items (Retry).
pub fn retry_items(e: &Entry, only: Option<&str>) -> Vec<Item> {
    let st = e.state.lock().unwrap_or_else(|e| e.into_inner());
    st.failed
        .iter()
        .filter(|f| only.is_none_or(|o| o == f.src))
        .map(|f| Item {
            src: f.src.clone().into(),
            dst: f.dst.clone().into(),
        })
        .collect()
}

pub fn running_count(jobs: &Jobs) -> usize {
    jobs.running.load(Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use copyit_core::{FailKind, Options};
    use std::sync::atomic::AtomicU32;

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> TestDir {
            static N: AtomicU32 = AtomicU32::new(0);
            let n = N.fetch_add(1, Relaxed);
            let p =
                std::env::temp_dir().join(format!("copyit-jobs-test-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            TestDir(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn saved(id: u64, items: Vec<Item>) -> Saved {
        Saved {
            id,
            started: 100,
            spec: JobSpec {
                items,
                mode: Mode::Copy,
                options: Options::default(),
                done: Default::default(),
            },
            dest: "/dst".into(),
            files_total: 0,
            bytes_total: 0,
        }
    }

    fn new_entry(jobs: &Jobs, stage: Stage) -> Arc<Entry> {
        jobs.create(
            stage,
            Mode::Copy,
            vec![],
            None,
            &crate::settings::Settings::default(),
        )
    }

    #[test]
    fn launch_guard_checks_stage_and_reentry() {
        let jobs = Jobs::default();
        let e = new_entry(&jobs, Stage::Confirm);
        {
            let mut st = e.state.lock().unwrap_or_else(|e| e.into_inner());
            st.begin(LaunchFrom::Start).unwrap();
            assert_eq!(st.stage, Stage::Waiting);
            assert!(st.active);
            assert!(st.begin(LaunchFrom::Start).is_err());
            assert!(st.begin(LaunchFrom::New).is_err());
            assert!(st.begin(LaunchFrom::Retry).is_err());
        }

        let cut = new_entry(&jobs, Stage::Cut);
        assert!(cut
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .begin(LaunchFrom::Start)
            .is_ok());

        let fresh = new_entry(&jobs, Stage::Waiting);
        {
            let mut st = fresh.state.lock().unwrap_or_else(|e| e.into_inner());
            st.begin(LaunchFrom::New).unwrap();
            assert!(st.begin(LaunchFrom::New).is_err());
        }

        let waiting = new_entry(&jobs, Stage::Waiting);
        assert!(waiting
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .begin(LaunchFrom::Start)
            .is_err());

        let done = new_entry(&jobs, Stage::Done);
        assert!(done
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .begin(LaunchFrom::Retry)
            .is_err());
        {
            let mut st = done.state.lock().unwrap_or_else(|e| e.into_inner());
            st.failed.push(FailedFile {
                src: "/src/a".into(),
                dst: "/dst/a".into(),
                reason: FailKind::NotFound,
            });
            st.begin(LaunchFrom::Retry).unwrap();
            assert_eq!(st.stage, Stage::Waiting);
            assert!(st.begin(LaunchFrom::Retry).is_err());
        }
    }

    #[test]
    fn update_gate_refuses_non_terminal_jobs() {
        let jobs = Jobs::default();
        let waiting = new_entry(&jobs, Stage::Waiting);
        assert!(!jobs.begin_update());
        assert!(!jobs.update_pending());
        waiting
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stage = Stage::Done;
        assert!(jobs.begin_update());
        assert!(jobs.update_pending());
        jobs.release_update();
        assert!(!jobs.update_pending());

        let running = new_entry(&jobs, Stage::Running);
        assert!(!jobs.begin_update());
        running
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stage = Stage::Done;

        let confirm = new_entry(&jobs, Stage::Confirm);
        assert!(!jobs.begin_update());
        confirm
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stage = Stage::Error;

        let cut = new_entry(&jobs, Stage::Cut);
        assert!(!jobs.begin_update());
        cut.state.lock().unwrap_or_else(|e| e.into_inner()).stage = Stage::Done;

        assert!(jobs.begin_update());
        jobs.release_update();
    }

    #[test]
    fn update_gate_blocks_launches_until_released() {
        let jobs = Jobs::default();
        assert!(jobs.begin_update());
        let entry = new_entry(&jobs, Stage::Confirm);
        let err = jobs
            .begin_launch(&entry, LaunchFrom::Start)
            .expect_err("launch must be refused while an update is pending");
        assert!(err.contains("update"));
        {
            let st = entry.state.lock().unwrap_or_else(|e| e.into_inner());
            assert_eq!(st.stage, Stage::Confirm);
            assert!(!st.active);
        }

        jobs.release_update();
        jobs.begin_launch(&entry, LaunchFrom::Start).unwrap();
        {
            let st = entry.state.lock().unwrap_or_else(|e| e.into_inner());
            assert_eq!(st.stage, Stage::Waiting);
            assert!(st.active);
        }
    }

    #[test]
    fn shutdown_only_after_a_clean_finish() {
        assert!(shutdown_after("shutdown", false, false, 0));
        assert!(!shutdown_after("shutdown", true, false, 0), "cancelled");
        assert!(!shutdown_after("shutdown", false, true, 0), "start error");
        assert!(!shutdown_after("shutdown", false, false, 1), "failed files");
        assert!(!shutdown_after("nothing", false, false, 0));
    }

    #[test]
    fn journal_writes_atomically_and_syncs_done() {
        let dir = TestDir::new();
        let item = Item {
            src: "/src/a.txt".into(),
            dst: "/dst/a.txt".into(),
        };
        let mut s = saved(11, vec![item]);
        let journal = Journal::create(dir.path(), &s);
        let json = dir.path().join("jobs/11.json");
        assert!(json.is_file());
        assert!(!dir.path().join("jobs/11.json.tmp").exists());
        let parsed: Saved = serde_json::from_slice(&fs::read(&json).unwrap()).unwrap();
        assert_eq!(parsed.id, 11);

        journal.done(Path::new("/src/a.txt"));
        assert_eq!(
            fs::read_to_string(dir.path().join("jobs/11.done")).unwrap(),
            "/src/a.txt\n"
        );

        s.files_total = 3;
        s.bytes_total = 4096;
        journal.update(&s);
        assert!(!dir.path().join("jobs/11.json.tmp").exists());
        let parsed: Saved = serde_json::from_slice(&fs::read(&json).unwrap()).unwrap();
        assert_eq!(parsed.files_total, 3);
        assert_eq!(parsed.bytes_total, 4096);

        journal.remove();
        assert!(!json.exists());
        assert!(!dir.path().join("jobs/11.done").exists());
    }

    #[test]
    fn corrupt_journal_is_quarantined() {
        let dir = TestDir::new();
        let jobs = dir.path().join("jobs");
        fs::create_dir_all(&jobs).unwrap();
        let bad = jobs.join("42.json");
        fs::write(&bad, b"{ not json").unwrap();
        assert!(interrupted(dir.path()).is_empty());
        assert!(!bad.exists());
        assert_eq!(
            fs::read(jobs.join("42.json.corrupt")).unwrap(),
            b"{ not json"
        );
    }

    #[test]
    fn discard_removes_known_partials() {
        let dir = TestDir::new();
        let item = Item {
            src: dir.path().join("a.txt"),
            dst: dir.path().join("out/a.txt"),
        };
        let journal = Journal::create(dir.path(), &saved(7, vec![item.clone()]));
        let partial = copyit_core::naming::partial_path(&item.src, &item.dst);
        fs::create_dir_all(partial.parent().unwrap()).unwrap();
        fs::write(&partial, b"partial").unwrap();
        assert!(partial.exists());
        drop(journal);

        discard(dir.path(), 7);
        assert!(!partial.exists());
        assert!(!dir.path().join("jobs/7.json").exists());
        assert!(!dir.path().join("jobs/7.done").exists());

        // A missing partial is not an error.
        clean_partials(&[item]);
    }

    #[test]
    fn panic_cleanup_guard_releases_everything() {
        let dir = TestDir::new();
        let jobs = Jobs::default();
        let entry = new_entry(&jobs, Stage::Waiting);
        let keys = vec!["C:".to_string()];
        assert!(jobs.drives.acquire(&keys, &|| false));
        {
            let mut st = entry.state.lock().unwrap_or_else(|e| e.into_inner());
            st.stage = Stage::Running;
            st.active = true;
        }
        // Keep the count above zero so dropping the last job (which writes
        // the real RunOnce registry key) is not triggered by the test.
        jobs.running.store(2, Relaxed);
        let journal = Arc::new(Journal::create(
            dir.path(),
            &saved(
                9,
                vec![Item {
                    src: "/src/a".into(),
                    dst: "/dst/a".into(),
                }],
            ),
        ));
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = Cleanup {
                jobs: &jobs,
                entry: &entry,
                keys: keys.clone(),
                acquired: true,
                counted: true,
                awake: true,
                journal: Some(journal.clone()),
                finished: false,
            };
            panic!("worker exploded");
        }));
        assert!(caught.is_err());
        assert!(jobs
            .drives
            .busy
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty());
        assert_eq!(jobs.running.load(Relaxed), 1);
        assert!(!dir.path().join("jobs/9.json").exists());
        assert!(!dir.path().join("jobs/9.done").exists());
        let st = entry.state.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(st.stage, Stage::Error);
        assert!(!st.active);
    }
}
