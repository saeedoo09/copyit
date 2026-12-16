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
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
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

/// One running job per drive at a time, when the setting is on.
#[derive(Default)]
struct Drives {
    busy: Mutex<HashSet<String>>,
    cv: Condvar,
}

impl Drives {
    fn acquire(&self, keys: &[String], cancelled: &dyn Fn() -> bool) -> bool {
        let mut busy = self.busy.lock().unwrap();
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
                .unwrap()
                .0;
        }
    }
    fn release(&self, keys: &[String]) {
        let mut busy = self.busy.lock().unwrap();
        for k in keys {
            busy.remove(k);
        }
        self.cv.notify_all();
    }
}

#[derive(Default)]
pub struct Jobs {
    next: AtomicU64,
    map: Mutex<Vec<Arc<Entry>>>,
    drives: Drives,
    running: AtomicUsize,
}

impl Jobs {
    pub fn get(&self, id: u64) -> Option<Arc<Entry>> {
        self.map
            .lock()
            .unwrap()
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
            }),
            cv: Condvar::new(),
            cancel: AtomicBool::new(false),
            qseq: AtomicU64::new(0),
        });
        self.map.lock().unwrap().push(e.clone());
        e
    }

    /// Explorer starts copyIT once per selected file for "Copy to…"; the
    /// files that arrive within a moment join the window already open.
    pub fn join_recent_confirm(&self, mode: Mode, sources: &[PathBuf]) -> Option<Arc<Entry>> {
        let map = self.map.lock().unwrap();
        let e = map
            .iter()
            .rev()
            .find(|e| e.created.elapsed() < Duration::from_millis(1500))?;
        let mut st = e.state.lock().unwrap();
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
        self.map.lock().unwrap().retain(|e| e.id != id);
    }
}

pub fn poll(e: &Entry) -> Poll {
    let st = e.state.lock().unwrap();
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
    e.state.lock().unwrap().job.clone()
}

pub fn set_when_done(e: &Entry, v: String) {
    e.state.lock().unwrap().when_done = v;
}

pub fn set_verify(e: &Entry, on: bool) {
    let mut st = e.state.lock().unwrap();
    st.verify = on;
    if let Some(j) = &st.job {
        j.set_verify(on);
    }
}

/// The UI's answer to the open question with number `seq`.
pub fn answer(e: &Entry, seq: u64, value: Value) {
    let mut st = e.state.lock().unwrap();
    if st.question.as_ref().map(|q| q.0) == Some(seq) {
        st.answer = Some(value);
        e.cv.notify_all();
    }
}

pub fn cancel(e: &Entry) {
    e.cancel.store(true, Relaxed);
    let mut st = e.state.lock().unwrap();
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
            let _ = fs::write(dir.join(format!("{}.json", saved.id)), b);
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
            let _ = fs::write(self.dir.join(format!("{}.json", self.id)), b);
        }
    }
    fn done(&self, src: &Path) {
        if let Some(f) = self.done.lock().unwrap().as_mut() {
            let _ = writeln!(f, "{}", src.to_string_lossy());
        }
    }
    fn remove(&self) {
        self.done.lock().unwrap().take();
        let _ = fs::remove_file(self.dir.join(format!("{}.json", self.id)));
        let _ = fs::remove_file(self.dir.join(format!("{}.done", self.id)));
    }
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
        let Some(mut saved) = fs::read(&p)
            .ok()
            .and_then(|b| serde_json::from_slice::<Saved>(&b).ok())
        else {
            let _ = fs::remove_file(&p);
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
    let _ = fs::remove_file(dir.join(format!("{id}.json")));
    let _ = fs::remove_file(dir.join(format!("{id}.done")));
}

// ------------------------------------------------------------------ running

struct Asker {
    app: AppHandle,
    entry: Arc<Entry>,
    journal: Journal,
}

impl Asker {
    fn lang(&self) -> Lang {
        Lang::resolve(&self.app.state::<App>().settings().lang)
    }

    fn ask(&self, q: Question) -> Value {
        let seq = self.entry.qseq.fetch_add(1, Relaxed) + 1;
        {
            let mut st = self.entry.state.lock().unwrap();
            st.answer = None;
            st.question = Some((seq, q));
        }
        self.alert(i18n::needs_decision(self.lang()), None);
        let mut st = self.entry.state.lock().unwrap();
        while st.answer.is_none() && !self.entry.cancel.load(Relaxed) {
            st = self.entry.cv.wait(st).unwrap();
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
        let mut st = self.entry.state.lock().unwrap();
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
            let st = self.entry.state.lock().unwrap();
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
) {
    let app = app.clone();
    {
        let mut st = entry.state.lock().unwrap();
        spec.options.verify = st.verify;
        st.mode = spec.mode;
        st.stage = Stage::Waiting;
        st.summary = None;
        st.start_error = None;
        st.failed.clear();
        st.recent.clear();
        st.job = None;
        st.shutdown_at = None;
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

    std::thread::spawn(move || {
        let state = app.state::<App>();
        let jobs = &state.jobs;
        let settings = state.settings();
        let keys = if settings.queue_per_drive {
            volumes(&spec)
        } else {
            vec![]
        };
        let cancelled = || entry.cancel.load(Relaxed);
        if !jobs.drives.acquire(&keys, &cancelled) {
            let mut st = entry.state.lock().unwrap();
            st.stage = Stage::Done;
            st.summary = Some(empty_summary(&entry, &spec));
            return;
        }

        let (id, started) = resumed_from.unwrap_or((entry.id, now_secs()));
        let job = Arc::new(Job::new(spec.clone()));
        {
            let mut st = entry.state.lock().unwrap();
            st.job = Some(job.clone());
            st.stage = Stage::Running;
        }
        if cancelled() {
            job.cancel();
        }
        if jobs.running.fetch_add(1, Relaxed) == 0 {
            platform::set_run_once(true);
        }
        platform::keep_awake(true);
        let dest = entry.state.lock().unwrap().dest.clone().unwrap_or_default();
        let mut saved = Saved {
            id,
            started,
            spec: spec.clone(),
            dest: dest.to_string_lossy().into(),
            files_total: 0,
            bytes_total: 0,
        };
        let journal = Journal::create(&state.data_dir, &saved);
        let asker = Asker {
            app: app.clone(),
            entry: entry.clone(),
            journal,
        };

        let mut noted = false;
        let result = std::thread::scope(|s| {
            let worker = s.spawn(|| job.run(&asker));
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
            worker.join().expect("job thread")
        });

        platform::keep_awake(false);
        jobs.drives.release(&keys);
        asker.journal.remove();
        if jobs.running.fetch_sub(1, Relaxed) == 1 {
            platform::set_run_once(false);
        }

        match result {
            Ok(summary) => finish(&app, &entry, &spec, started, summary, &dest),
            Err(e) => {
                let mut st = entry.state.lock().unwrap();
                st.stage = Stage::Error;
                st.start_error = Some(e);
            }
        }
    });
}

fn empty_summary(entry: &Entry, spec: &JobSpec) -> history::Entry {
    let st = entry.state.lock().unwrap();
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
    let when_done = {
        let mut st = entry.state.lock().unwrap();
        st.failed = failed.clone();
        st.summary = Some(h);
        st.stage = Stage::Done;
        st.when_done.clone()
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

    if when_done == "shutdown" && !s.cancelled {
        platform::shutdown(true);
        entry.state.lock().unwrap().shutdown_at = Some(now_secs() + 60);
    }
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
    let st = e.state.lock().unwrap();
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
