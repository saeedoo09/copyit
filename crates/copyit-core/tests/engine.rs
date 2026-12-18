//! End-to-end tests of the engine on real files in temporary folders.
#![allow(clippy::cloned_ref_to_slice_refs)]

use copyit_core::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

struct Answers {
    conflict: ConflictAnswer,
    asked: AtomicUsize,
    events: Mutex<Vec<Event>>,
}

impl Answers {
    fn new(conflict: ConflictAnswer) -> Self {
        Answers {
            conflict,
            asked: AtomicUsize::new(0),
            events: Mutex::new(vec![]),
        }
    }
    fn outcomes(&self) -> Vec<(PathBuf, Outcome)> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                Event::FileDone { dst, outcome, .. } => Some((dst.clone(), *outcome)),
                _ => None,
            })
            .collect()
    }
}

impl Delegate for Answers {
    fn event(&self, e: Event) {
        self.events.lock().unwrap().push(e);
    }
    fn conflict(&self, _: &Conflict) -> ConflictAnswer {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.conflict
    }
    fn error(&self, _: &Failure) -> ErrorAnswer {
        ErrorAnswer::Skip
    }
    fn space(&self, _: u64, _: u64) -> SpaceAnswer {
        SpaceAnswer::StartAnyway
    }
}

fn skip_all() -> Answers {
    Answers::new(ConflictAnswer::Choose {
        choice: ConflictChoice::Skip,
        apply_all: true,
    })
}

fn opts() -> Options {
    Options {
        retry_delay: Duration::from_millis(10),
        ..Options::default()
    }
}

fn write(p: &Path, data: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

fn set_mtime(p: &Path, t: SystemTime) {
    fs::File::options()
        .write(true)
        .open(p)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

fn pattern(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}

fn no_partials(dir: &Path) -> bool {
    walk(dir)
        .iter()
        .all(|p| !p.to_string_lossy().ends_with(".copyit-part"))
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            }
            out.push(p);
        }
    }
    out
}

fn run(spec: JobSpec, d: &Answers) -> Summary {
    Job::new(spec).run(d).expect("job starts")
}

#[test]
fn copies_a_tree_with_verification_and_dates() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("Graduation");
    write(&src.join("a.txt"), b"hello");
    write(&src.join("empty.bin"), b"");
    write(
        &src.join("data/train.csv"),
        &pattern(3 * 1024 * 1024 + 7, 1),
    );
    write(&src.join("data/deep/x.jpg"), &pattern(5000, 2));
    fs::create_dir_all(src.join("nothing-inside")).unwrap();
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    set_mtime(&src.join("a.txt"), old);

    let dest = t.path().join("Backup");
    fs::create_dir_all(&dest).unwrap();
    let d = skip_all();
    let job = Job::new(JobSpec::into_folder(
        &[src.clone()],
        &dest,
        Mode::Copy,
        opts(),
    ));
    let s = job.run(&d).unwrap();

    assert_eq!(s.files_total, 4);
    assert_eq!(s.files_done, 4);
    assert_eq!(s.verified, 4);
    assert!(s.failed.is_empty());
    let out = dest.join("Graduation");
    assert_eq!(
        fs::read(out.join("data/train.csv")).unwrap(),
        pattern(3 * 1024 * 1024 + 7, 1)
    );
    assert_eq!(fs::read(out.join("a.txt")).unwrap(), b"hello");
    assert_eq!(fs::read(out.join("empty.bin")).unwrap(), b"");
    assert!(out.join("nothing-inside").is_dir());
    assert_eq!(
        fs::metadata(out.join("a.txt")).unwrap().modified().unwrap(),
        old
    );
    assert!(no_partials(&dest));
    assert!(src.join("a.txt").exists(), "copy keeps the original");

    let snap = job.snapshot();
    assert_eq!(snap.phase, Phase::Done);
    assert!(
        (snap.fraction - 1.0).abs() < 1e-9,
        "bar ends full: {}",
        snap.fraction
    );
    assert_eq!(snap.bytes_copied, s.bytes_total);
}

#[test]
fn copies_in_parallel() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("many");
    for i in 0..60 {
        write(
            &src.join(format!("f{i:03}.txt")),
            &pattern(1000 + i, i as u8),
        );
    }
    let dest = t.path().join("out");
    let d = skip_all();
    let s = run(
        JobSpec::into_folder(
            &[src.clone()],
            &dest,
            Mode::Copy,
            Options {
                parallel: Some(4),
                ..opts()
            },
        ),
        &d,
    );
    assert_eq!(s.files_done, 60);
    for i in 0..60 {
        assert_eq!(
            fs::read(dest.join(format!("many/f{i:03}.txt"))).unwrap(),
            pattern(1000 + i, i as u8)
        );
    }
}

fn conflict_setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let dest = t.path().join("dest");
    for n in ["a.txt", "b.txt", "c.txt"] {
        write(&src.join(n), format!("new {n}").as_bytes());
        write(&dest.join(n), format!("old {n}").as_bytes());
    }
    (t, src, dest)
}

fn files_of(dir: &Path) -> Vec<PathBuf> {
    ["a.txt", "b.txt", "c.txt"]
        .iter()
        .map(|n| dir.join(n))
        .collect()
}

#[test]
fn conflict_policies() {
    for (choice, expect_a, extra) in [
        (ConflictChoice::Skip, "old a.txt", None),
        (ConflictChoice::Replace, "new a.txt", None),
        (
            ConflictChoice::KeepBoth,
            "old a.txt",
            Some(("a (2).txt", "new a.txt")),
        ),
    ] {
        let (_t, src, dest) = conflict_setup();
        let d = skip_all();
        let o = Options {
            on_conflict: ConflictPolicy::Always(choice),
            ..opts()
        };
        run(
            JobSpec::into_folder(&files_of(&src), &dest, Mode::Copy, o),
            &d,
        );
        assert_eq!(
            fs::read_to_string(dest.join("a.txt")).unwrap(),
            expect_a,
            "{choice:?}"
        );
        if let Some((name, content)) = extra {
            assert_eq!(fs::read_to_string(dest.join(name)).unwrap(), content);
        }
        assert_eq!(d.asked.load(Ordering::SeqCst), 0, "a setting never asks");
    }
}

#[test]
fn replace_if_newer_compares_dates() {
    let (_t, src, dest) = conflict_setup();
    let ft = |secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
    set_mtime(&src.join("a.txt"), ft(2_000_000_000)); // newer
    set_mtime(&dest.join("a.txt"), ft(1_000_000_000));
    set_mtime(&src.join("b.txt"), ft(1_000_000_000)); // older
    set_mtime(&dest.join("b.txt"), ft(2_000_000_000));
    let d = Answers::new(ConflictAnswer::Choose {
        choice: ConflictChoice::ReplaceIfNewer,
        apply_all: true,
    });
    let s = run(
        JobSpec::into_folder(&files_of(&src), &dest, Mode::Copy, opts()),
        &d,
    );
    assert_eq!(fs::read_to_string(dest.join("a.txt")).unwrap(), "new a.txt");
    assert_eq!(fs::read_to_string(dest.join("b.txt")).unwrap(), "old b.txt");
    assert_eq!(
        d.asked.load(Ordering::SeqCst),
        1,
        "do this for all: asked once"
    );
    assert!(s.skipped >= 1);
}

#[test]
fn asks_each_time_without_apply_all() {
    let (_t, src, dest) = conflict_setup();
    let d = Answers::new(ConflictAnswer::Choose {
        choice: ConflictChoice::Skip,
        apply_all: false,
    });
    run(
        JobSpec::into_folder(&files_of(&src), &dest, Mode::Copy, opts()),
        &d,
    );
    assert_eq!(d.asked.load(Ordering::SeqCst), 3);
}

#[test]
fn cancel_from_conflict_dialog() {
    let (_t, src, dest) = conflict_setup();
    let d = Answers::new(ConflictAnswer::Cancel);
    let s = run(
        JobSpec::into_folder(&files_of(&src), &dest, Mode::Copy, opts()),
        &d,
    );
    assert!(s.cancelled);
    assert_eq!(fs::read_to_string(dest.join("c.txt")).unwrap(), "old c.txt");
}

#[test]
fn same_folder_makes_a_copy() {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("report.docx");
    write(&f, b"r");
    let d = skip_all();
    let o = Options {
        copy_word: "نسخة".into(),
        ..opts()
    };
    run(
        JobSpec::into_folder(&[f.clone()], t.path(), Mode::Copy, o.clone()),
        &d,
    );
    run(
        JobSpec::into_folder(&[f.clone()], t.path(), Mode::Copy, o),
        &d,
    );
    assert!(t.path().join("report - نسخة.docx").exists());
    assert!(t.path().join("report - نسخة (2).docx").exists());
}

#[test]
fn refuses_to_copy_a_folder_into_itself() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("proj");
    write(&src.join("x"), b"x");
    let err = Job::new(JobSpec::into_folder(
        &[src.clone()],
        &src.join("sub"),
        Mode::Copy,
        opts(),
    ))
    .run(&skip_all())
    .unwrap_err();
    assert!(matches!(err, StartError::DestInsideSource { .. }));
}

#[test]
fn move_renames_on_the_same_drive() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("photos");
    write(&src.join("1.jpg"), b"1");
    write(&src.join("sub/2.jpg"), b"2");
    let dest = t.path().join("archive");
    fs::create_dir_all(&dest).unwrap();
    let d = skip_all();
    let s = run(
        JobSpec::into_folder(&[src.clone()], &dest, Mode::Move, opts()),
        &d,
    );
    assert_eq!(s.files_done, 2);
    assert!(!src.exists());
    assert_eq!(fs::read(dest.join("photos/sub/2.jpg")).unwrap(), b"2");
    assert!(d.outcomes().iter().all(|(_, o)| *o == Outcome::Renamed));
}

#[test]
fn move_merges_into_an_existing_folder() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("photos");
    write(&src.join("1.jpg"), b"new1");
    write(&src.join("sub/2.jpg"), b"2");
    let dest = t.path().join("archive");
    write(&dest.join("photos/1.jpg"), b"old1");
    let d = Answers::new(ConflictAnswer::Choose {
        choice: ConflictChoice::Replace,
        apply_all: true,
    });
    let s = run(
        JobSpec::into_folder(&[src.clone()], &dest, Mode::Move, opts()),
        &d,
    );
    assert_eq!(s.files_done, 2);
    assert_eq!(fs::read(dest.join("photos/1.jpg")).unwrap(), b"new1");
    assert!(!src.exists(), "emptied source folders are removed");
}

#[test]
fn move_keeps_skipped_originals() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("photos");
    write(&src.join("1.jpg"), b"new1");
    write(&src.join("2.jpg"), b"2");
    let dest = t.path().join("archive");
    write(&dest.join("photos/1.jpg"), b"old1");
    run(
        JobSpec::into_folder(&[src.clone()], &dest, Mode::Move, opts()),
        &skip_all(),
    );
    assert_eq!(
        fs::read(src.join("1.jpg")).unwrap(),
        b"new1",
        "skipped file stays"
    );
    assert!(!src.join("2.jpg").exists());
    assert_eq!(fs::read(dest.join("photos/1.jpg")).unwrap(), b"old1");
}

#[test]
fn resume_skips_finished_files() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("s");
    write(&src.join("done.txt"), b"source");
    write(&src.join("todo.txt"), b"todo");
    let dest = t.path().join("d");
    write(&dest.join("s/done.txt"), b"already copied earlier");
    let mut spec = JobSpec::into_folder(&[src.clone()], &dest, Mode::Copy, opts());
    spec.done.insert(src.join("done.txt"));
    let d = skip_all();
    let s = run(spec, &d);
    assert_eq!(
        d.asked.load(Ordering::SeqCst),
        0,
        "finished files are not conflicts"
    );
    assert_eq!(
        fs::read(dest.join("s/done.txt")).unwrap(),
        b"already copied earlier"
    );
    assert_eq!(fs::read(dest.join("s/todo.txt")).unwrap(), b"todo");
    assert_eq!(s.files_done, 2);
}

#[cfg(unix)]
#[test]
fn links_and_missing_files() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("s");
    write(&src.join("real/file.txt"), b"real");
    std::os::unix::fs::symlink(src.join("real"), src.join("linked-folder")).unwrap();
    std::os::unix::fs::symlink(src.join("real/file.txt"), src.join("linked-file.txt")).unwrap();
    let dest = t.path().join("d");
    let d = skip_all();
    let missing = t.path().join("not-there.txt");
    let s = run(
        JobSpec::into_folder(&[src.clone(), missing], &dest, Mode::Copy, opts()),
        &d,
    );
    assert_eq!(
        fs::read(dest.join("s/linked-file.txt")).unwrap(),
        b"real",
        "file links copy the file"
    );
    assert!(
        !dest.join("s/linked-folder").exists(),
        "folder links are skipped"
    );
    let reasons: Vec<_> = s.failed.iter().map(|f| f.reason).collect();
    assert!(reasons.contains(&FailKind::LinkedFolder));
    assert!(reasons.contains(&FailKind::NotFound));
}

#[test]
fn cancel_leaves_no_partial_file() {
    let t = tempfile::tempdir().unwrap();
    let big = t.path().join("big.bin");
    write(&big, &pattern(64 * 1024 * 1024, 9));
    let dest = t.path().join("d");
    fs::create_dir_all(&dest).unwrap();
    let job = Arc::new(Job::new(JobSpec::into_folder(
        &[big],
        &dest,
        Mode::Copy,
        opts(),
    )));
    job.pause();
    let j = job.clone();
    let h = std::thread::spawn(move || j.run(&skip_all()).unwrap());
    while job.snapshot().current.is_empty() {
        std::thread::sleep(Duration::from_millis(5));
    }
    job.cancel();
    let s = h.join().unwrap();
    assert!(s.cancelled);
    assert!(!dest.join("big.bin").exists());
    assert!(no_partials(&dest));
}

#[test]
fn skip_the_current_file() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("s");
    write(&src.join("a-big.bin"), &pattern(16 * 1024 * 1024, 3));
    write(&src.join("b-small.txt"), b"small");
    let dest = t.path().join("d");
    let job = Arc::new(Job::new(JobSpec::into_folder(
        &[src],
        &dest,
        Mode::Copy,
        Options {
            parallel: Some(1),
            ..opts()
        },
    )));
    job.pause();
    let j = job.clone();
    let d = Arc::new(skip_all());
    let d2 = d.clone();
    let h = std::thread::spawn(move || j.run(&*d2).unwrap());
    let index = loop {
        if let Some(c) = job.snapshot().current.first() {
            break c.index;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    job.skip(index);
    job.resume();
    let s = h.join().unwrap();
    assert_eq!(s.files_done, 1);
    assert!(!dest.join("s/a-big.bin").exists());
    assert_eq!(fs::read(dest.join("s/b-small.txt")).unwrap(), b"small");
    assert!(no_partials(&dest));
    assert!(d.outcomes().iter().any(|(_, o)| *o
        == Outcome::Skipped {
            reason: SkipReason::User
        }));
}

#[test]
fn duplicate_basenames_are_kept_apart() {
    let t = tempfile::tempdir().unwrap();
    let a = t.path().join("a");
    let b = t.path().join("b");
    write(&a.join("report.txt"), b"from a");
    write(&b.join("report.txt"), b"from b");
    let dest = t.path().join("out");
    fs::create_dir_all(&dest).unwrap();
    let d = skip_all();
    let s = run(
        JobSpec::into_folder(
            &[a.join("report.txt"), b.join("report.txt")],
            &dest,
            Mode::Copy,
            Options {
                parallel: Some(2),
                ..opts()
            },
        ),
        &d,
    );
    assert_eq!(s.files_done, 2);
    assert!(s.failed.is_empty());
    assert_eq!(fs::read(dest.join("report.txt")).unwrap(), b"from a");
    assert_eq!(fs::read(dest.join("report (2).txt")).unwrap(), b"from b");
    assert!(no_partials(&dest));
}

#[test]
fn overlapping_sources_do_not_copy_the_same_file_twice() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("folder");
    write(&src.join("a.txt"), b"a");
    write(&src.join("b.txt"), b"b");
    let dest = t.path().join("out");
    let spec = JobSpec {
        items: vec![
            Item {
                src: src.clone(),
                dst: dest.join("folder"),
            },
            Item {
                src: src.join("a.txt"),
                dst: dest.join("folder/a.txt"),
            },
        ],
        mode: Mode::Copy,
        options: opts(),
        done: Default::default(),
    };
    let d = skip_all();
    let s = run(spec, &d);
    assert_eq!(s.files_done, 2);
    assert_eq!(fs::read(dest.join("folder/a.txt")).unwrap(), b"a");
    assert_eq!(fs::read(dest.join("folder/b.txt")).unwrap(), b"b");
    assert!(fs::symlink_metadata(dest.join("folder/a (2).txt")).is_err());
    assert!(no_partials(&dest));
}

#[test]
fn rename_no_replace_refuses_to_overwrite() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("new.txt");
    let dst = t.path().join("existing.txt");
    write(&src, b"new");
    write(&dst, b"old");
    let err = copyit_core::platform::rename_no_replace(&src, &dst).unwrap_err();
    assert!(copyit_core::platform::is_already_exists(&err));
    assert_eq!(fs::read(&dst).unwrap(), b"old");
    assert_eq!(fs::read(&src).unwrap(), b"new");

    let free = t.path().join("free.txt");
    copyit_core::platform::rename_no_replace(&src, &free).unwrap();
    assert_eq!(fs::read(&free).unwrap(), b"new");
    assert!(!src.exists());
}

#[test]
fn a_file_created_before_finalize_is_not_overwritten() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("a.txt");
    write(&src, &pattern(100_000, 7));
    let dest = t.path().join("out");
    fs::create_dir_all(&dest).unwrap();
    let dst = dest.join("a.txt");
    let o = Options {
        on_conflict: ConflictPolicy::Always(ConflictChoice::KeepBoth),
        ..opts()
    };
    let job = Arc::new(Job::new(JobSpec::into_folder(
        &[src.clone()],
        &dest,
        Mode::Copy,
        o,
    )));
    job.pause();
    let j = job.clone();
    let d = Arc::new(skip_all());
    let d2 = d.clone();
    let h = std::thread::spawn(move || j.run(&*d2).unwrap());
    while job.snapshot().current.is_empty() {
        std::thread::sleep(Duration::from_millis(2));
    }
    fs::write(&dst, b"late file").unwrap();
    job.resume();
    let s = h.join().unwrap();
    assert_eq!(s.files_done, 1);
    assert_eq!(fs::read(&dst).unwrap(), b"late file");
    assert_eq!(
        fs::read(dest.join("a (2).txt")).unwrap(),
        pattern(100_000, 7)
    );
    assert!(no_partials(&dest));
}

#[test]
fn same_volume_move_waits_and_keeps_source_when_cancelled() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("photos");
    write(&src.join("1.jpg"), b"1");
    let dest = t.path().join("archive");
    fs::create_dir_all(&dest).unwrap();
    let job = Arc::new(Job::new(JobSpec::into_folder(
        &[src.clone()],
        &dest,
        Mode::Move,
        opts(),
    )));
    job.pause();
    let j = job.clone();
    let d = Arc::new(skip_all());
    let d2 = d.clone();
    let h = std::thread::spawn(move || j.run(&*d2).unwrap());
    while job.snapshot().phase != Phase::Copying {
        std::thread::sleep(Duration::from_millis(2));
    }
    job.cancel();
    let s = h.join().unwrap();
    assert!(s.cancelled);
    assert!(
        src.join("1.jpg").exists(),
        "a cancelled move keeps the source"
    );
    assert!(!dest.join("photos/1.jpg").exists());
}

#[test]
fn same_volume_move_honors_cancel_before_renaming_file() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("photo.jpg");
    write(&src, b"photo");
    let dest = t.path().join("archive");
    fs::create_dir_all(&dest).unwrap();
    let job = Arc::new(Job::new(JobSpec::into_folder(
        &[src.clone()],
        &dest,
        Mode::Move,
        opts(),
    )));
    job.pause();
    let j = job.clone();
    let d = Arc::new(skip_all());
    let d2 = d.clone();
    let h = std::thread::spawn(move || j.run(&*d2).unwrap());
    while job.snapshot().current.is_empty() {
        std::thread::sleep(Duration::from_millis(2));
    }
    job.cancel();
    let s = h.join().unwrap();
    assert!(s.cancelled);
    assert!(src.exists(), "a cancelled move keeps the source");
    assert!(!dest.join("photo.jpg").exists());
}

#[test]
fn same_volume_move_honors_skip_before_renaming_file() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("photo.jpg");
    write(&src, b"photo");
    let dest = t.path().join("archive");
    fs::create_dir_all(&dest).unwrap();
    let job = Arc::new(Job::new(JobSpec::into_folder(
        &[src.clone()],
        &dest,
        Mode::Move,
        opts(),
    )));
    job.pause();
    let j = job.clone();
    let d = Arc::new(skip_all());
    let d2 = d.clone();
    let h = std::thread::spawn(move || j.run(&*d2).unwrap());
    let index = loop {
        if let Some(c) = job.snapshot().current.first() {
            break c.index;
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    job.skip(index);
    job.resume();
    let s = h.join().unwrap();
    assert_eq!(s.skipped, 1);
    assert_eq!(s.files_done, 0);
    assert!(src.exists(), "a skipped move keeps the source");
    assert!(!dest.join("photo.jpg").exists());
}

#[cfg(unix)]
fn link_dir(target: &Path, link: &Path) -> bool {
    std::os::unix::fs::symlink(target, link).is_ok()
}

#[cfg(windows)]
fn link_dir(target: &Path, link: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("cmd")
        .raw_arg(format!(
            "/C mklink /J \"{}\" \"{}\"",
            link.display(),
            target.display()
        ))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(not(any(unix, windows)))]
fn link_dir(_target: &Path, _link: &Path) -> bool {
    false
}

#[test]
fn same_volume_move_does_not_move_a_folder_with_skipped_entries() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("photos");
    write(&src.join("one.txt"), b"one");
    let outside = t.path().join("outside");
    write(&outside.join("inside.txt"), b"inside");
    let link = src.join("linked");
    if !link_dir(&outside, &link) {
        return; // no link permission here
    }
    let dest = t.path().join("archive");
    fs::create_dir_all(&dest).unwrap();
    let d = skip_all();
    let s = run(
        JobSpec::into_folder(&[src.clone()], &dest, Mode::Move, opts()),
        &d,
    );
    assert_eq!(fs::read(dest.join("photos/one.txt")).unwrap(), b"one");
    assert!(
        fs::symlink_metadata(dest.join("photos/linked")).is_err(),
        "the skipped linked folder is not moved"
    );
    assert!(
        fs::symlink_metadata(&link).is_ok(),
        "the skipped linked folder stays in the source"
    );
    assert!(s.failed.iter().any(|f| f.reason == FailKind::LinkedFolder));
    assert!(!src.join("one.txt").exists());
    #[cfg(windows)]
    let _ = fs::remove_dir(&link);
    #[cfg(unix)]
    let _ = fs::remove_file(&link);
}

#[test]
fn bad_destination_is_a_start_error() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("a.txt");
    write(&src, b"a");
    // The folder the file would go into is a regular file.
    let blocked = t.path().join("out");
    write(&blocked, b"not a folder");
    let err = Job::new(JobSpec::into_folder(&[src], &blocked, Mode::Copy, opts()))
        .run(&skip_all())
        .unwrap_err();
    assert!(matches!(err, StartError::BadDestination { .. }), "{err:?}");
    assert_eq!(fs::read(&blocked).unwrap(), b"not a folder");
}

#[test]
fn creates_a_missing_destination_folder_for_a_single_file() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("a.txt");
    write(&src, b"a");
    let dest = t.path().join("new/nested");
    let s = run(
        JobSpec::into_folder(&[src], &dest, Mode::Copy, opts()),
        &skip_all(),
    );
    assert_eq!(s.files_done, 1);
    assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"a");
}

#[test]
fn move_into_a_missing_destination_folder_renames() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("photos");
    write(&src.join("1.jpg"), b"1");
    write(&src.join("sub/2.jpg"), b"2");
    let dest = t.path().join("archive/2026");
    let d = skip_all();
    let s = run(
        JobSpec::into_folder(&[src.clone()], &dest, Mode::Move, opts()),
        &d,
    );
    assert_eq!(s.files_done, 2);
    assert_eq!(
        s.verified, 0,
        "a same-drive move renames instead of copying"
    );
    assert!(d.outcomes().iter().all(|(_, o)| *o == Outcome::Renamed));
    assert!(!src.exists());
    assert_eq!(fs::read(dest.join("photos/sub/2.jpg")).unwrap(), b"2");
}
