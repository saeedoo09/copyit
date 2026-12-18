//! Walks the sources and turns a job into a flat list of folders and files.

use crate::error::{FailKind, StartError};
use crate::{naming, Item, JobSpec, Mode};
use std::collections::{HashMap, HashSet};
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub struct DirPlan {
    pub src: PathBuf,
    pub dst: PathBuf,
    pub meta: Metadata,
    pub item: usize,
}

pub struct FilePlan {
    pub src: PathBuf,
    pub dst: PathBuf,
    pub size: u64,
    pub item: usize,
    /// Finished by an earlier run (resume).
    pub done: bool,
}

pub struct ItemPlan {
    pub src: PathBuf,
    pub dst: PathBuf,
}

pub struct Plan {
    pub items: Vec<ItemPlan>,
    /// Parents before children.
    pub dirs: Vec<DirPlan>,
    pub files: Vec<FilePlan>,
    /// Things that are not copied, found while scanning (linked folders,
    /// unreadable folders).
    pub skipped: Vec<(PathBuf, PathBuf, FailKind)>,
    /// Items whose subtree contains something skipped.
    pub skipped_items: HashSet<usize>,
    pub bytes: u64,
    pub conflicts: usize,
}

fn norm(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\");
    let s = s.trim_end_matches('\\').to_string();
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s
    }
}

/// `inner` is `outer` or inside it.
fn is_within(inner: &Path, outer: &Path) -> bool {
    let (i, o) = (norm(inner), norm(outer));
    i == o || i.starts_with(&(o + "\\"))
}

/// Finds a destination that is not already planned. Returns `None` when the
/// same source is already planned at that destination (an overlapping item).
fn free_dst(
    claimed: &HashMap<String, String>,
    src: &Path,
    dst: &Path,
    is_dir: bool,
) -> Option<PathBuf> {
    let src_key = norm(src);
    let mut candidate = dst.to_path_buf();
    loop {
        let key = norm(&candidate);
        match claimed.get(&key) {
            None => return Some(candidate),
            Some(previous) if *previous == src_key => return None,
            Some(_) => {
                candidate = naming::keep_both(&candidate, is_dir, |p| {
                    fs::symlink_metadata(p).is_ok() || claimed.contains_key(&norm(p))
                });
            }
        }
    }
}

fn claim(
    claimed: &mut HashMap<String, String>,
    src: &Path,
    dst: &Path,
    is_dir: bool,
) -> Option<PathBuf> {
    let dst = free_dst(claimed, src, dst, is_dir)?;
    claimed.insert(norm(&dst), norm(src));
    Some(dst)
}

pub fn scan(
    spec: &JobSpec,
    cancelled: &dyn Fn() -> bool,
    report: &mut dyn FnMut(u64, u64),
) -> Result<Plan, StartError> {
    if spec.items.is_empty() {
        return Err(StartError::Empty);
    }
    let mut plan = Plan {
        items: vec![],
        dirs: vec![],
        files: vec![],
        skipped: vec![],
        skipped_items: HashSet::new(),
        bytes: 0,
        conflicts: 0,
    };
    let mut claimed: HashMap<String, String> = HashMap::new();
    let mut last = Instant::now();

    'items: for Item { src, dst } in &spec.items {
        let item = plan.items.len();
        let lmeta = match fs::symlink_metadata(src) {
            Ok(m) => m,
            Err(e) => {
                plan.skipped
                    .push((src.clone(), dst.clone(), FailKind::from_io(&e)));
                continue;
            }
        };
        // A link given directly is followed, unless it points at a folder.
        let meta = if lmeta.file_type().is_symlink() {
            match fs::metadata(src) {
                Ok(m) if m.is_dir() => {
                    plan.skipped
                        .push((src.clone(), dst.clone(), FailKind::LinkedFolder));
                    continue;
                }
                Ok(m) => m,
                Err(e) => {
                    plan.skipped
                        .push((src.clone(), dst.clone(), FailKind::from_io(&e)));
                    continue;
                }
            }
        } else {
            lmeta
        };
        let is_dir = meta.is_dir();

        let mut dst = dst.clone();
        if norm(&dst) == norm(src) {
            match spec.mode {
                // Moving something onto itself: nothing to do.
                Mode::Move => continue,
                Mode::Copy => {
                    dst = naming::same_folder_copy(&dst, is_dir, &spec.options.copy_word, |p| {
                        fs::symlink_metadata(p).is_ok() || claimed.contains_key(&norm(p))
                    })
                }
            }
        } else if is_dir && is_within(&dst, src) {
            return Err(StartError::DestInsideSource {
                source: src.to_string_lossy().into(),
            });
        }
        let Some(dst) = free_dst(&claimed, src, &dst, is_dir) else {
            continue 'items;
        };
        plan.items.push(ItemPlan {
            src: src.clone(),
            dst: dst.clone(),
        });

        if !is_dir {
            add_file(&mut plan, &mut claimed, spec, src.clone(), dst, &meta, item);
            continue;
        }

        // Folders: walk with a stack, sorted by name so the order is stable.
        let mut stack = vec![(src.clone(), dst, meta)];
        while let Some((sdir, ddir, dmeta)) = stack.pop() {
            if cancelled() {
                break;
            }
            let Some(ddir) = claim(&mut claimed, &sdir, &ddir, true) else {
                plan.skipped_items.insert(item);
                continue;
            };
            plan.dirs.push(DirPlan {
                src: sdir.clone(),
                dst: ddir.clone(),
                meta: dmeta,
                item,
            });
            let mut entries: Vec<_> = match fs::read_dir(&sdir) {
                Ok(rd) => rd.filter_map(Result::ok).collect(),
                Err(e) => {
                    plan.skipped
                        .push((sdir.clone(), ddir.clone(), FailKind::from_io(&e)));
                    plan.skipped_items.insert(item);
                    continue;
                }
            };
            entries.sort_by_key(|e| e.file_name());
            let mut subdirs = vec![];
            for e in entries {
                let s = e.path();
                let d = ddir.join(e.file_name());
                let lm = match fs::symlink_metadata(&s) {
                    Ok(m) => m,
                    Err(err) => {
                        plan.skipped.push((s, d, FailKind::from_io(&err)));
                        plan.skipped_items.insert(item);
                        continue;
                    }
                };
                if lm.file_type().is_symlink() {
                    match fs::metadata(&s) {
                        Ok(m) if m.is_dir() => {
                            plan.skipped.push((s, d, FailKind::LinkedFolder));
                            plan.skipped_items.insert(item);
                        }
                        Ok(m) => {
                            if !add_file(&mut plan, &mut claimed, spec, s, d, &m, item) {
                                plan.skipped_items.insert(item);
                            }
                        }
                        Err(err) => {
                            plan.skipped.push((s, d, FailKind::from_io(&err)));
                            plan.skipped_items.insert(item);
                        }
                    }
                } else if lm.is_dir() {
                    subdirs.push((s, d, lm));
                } else if !add_file(&mut plan, &mut claimed, spec, s, d, &lm, item) {
                    plan.skipped_items.insert(item);
                }
                if last.elapsed() > Duration::from_millis(200) {
                    report(plan.files.len() as u64, plan.bytes);
                    last = Instant::now();
                }
            }
            // Reverse so the stack pops them in name order.
            stack.extend(subdirs.into_iter().rev());
        }
    }
    Ok(plan)
}

fn add_file(
    plan: &mut Plan,
    claimed: &mut HashMap<String, String>,
    spec: &JobSpec,
    src: PathBuf,
    dst: PathBuf,
    meta: &Metadata,
    item: usize,
) -> bool {
    let Some(dst) = claim(claimed, &src, &dst, false) else {
        return false;
    };
    let done = spec.done.contains(&src);
    let exists = !done && fs::symlink_metadata(&dst).is_ok();
    if exists {
        plan.conflicts += 1;
    }
    plan.bytes += meta.len();
    plan.files.push(FilePlan {
        src,
        dst,
        size: meta.len(),
        item,
        done,
    });
    true
}
