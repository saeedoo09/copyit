//! New names for "Keep both" and for copies made in the same folder.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

fn split(path: &Path, is_dir: bool) -> (PathBuf, OsString, OsString) {
    let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
    if is_dir {
        let name = path.file_name().map(OsString::from).unwrap_or_default();
        return (parent, name, OsString::new());
    }
    let stem = path.file_stem().map(OsString::from).unwrap_or_default();
    let ext = match path.extension() {
        Some(e) => {
            let mut s = OsString::from(".");
            s.push(e);
            s
        }
        None => OsString::new(),
    };
    (parent, stem, ext)
}

fn build(parent: &Path, stem: &OsString, middle: &str, ext: &OsString) -> PathBuf {
    let mut name = stem.clone();
    name.push(middle);
    name.push(ext);
    parent.join(name)
}

/// `report.docx` → `report (2).docx`, or the first number that is free.
pub fn keep_both(path: &Path, is_dir: bool, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let (parent, stem, ext) = split(path, is_dir);
    (2u32..)
        .map(|n| build(&parent, &stem, &format!(" ({n})"), &ext))
        .find(|p| !taken(p))
        .expect("an unused name exists")
}

/// Copying into the folder the file is already in, as Explorer does:
/// `report.docx` → `report - Copy.docx`, then `report - Copy (2).docx`.
/// `word` is "Copy" or its translation.
pub fn same_folder_copy(
    path: &Path,
    is_dir: bool,
    word: &str,
    taken: impl Fn(&Path) -> bool,
) -> PathBuf {
    let (parent, stem, ext) = split(path, is_dir);
    let first = build(&parent, &stem, &format!(" - {word}"), &ext);
    if !taken(&first) {
        return first;
    }
    (2u32..)
        .map(|n| build(&parent, &stem, &format!(" - {word} ({n})"), &ext))
        .find(|p| !taken(p))
        .expect("an unused name exists")
}

/// The hidden file a copy is written to before it gets its real name.
/// Short and fixed for a given source and destination, so two plan entries
/// never share one. A resumed job starts the file again from the beginning
/// (it is truncated), so nothing from the old partial is reused.
pub fn partial_path(src: &Path, dst: &Path) -> PathBuf {
    let mut hasher = blake3::Hasher::new();
    let s = src.as_os_str().as_encoded_bytes();
    let d = dst.as_os_str().as_encoded_bytes();
    hasher.update(&(s.len() as u64).to_le_bytes());
    hasher.update(s);
    hasher.update(d);
    let hash = hasher.finalize();
    let short = &hash.to_hex()[..16];
    dst.parent()
        .unwrap_or(Path::new(""))
        .join(format!(".~{short}.copyit-part"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_both_counts_up() {
        let taken = |p: &Path| p.ends_with("a (2).txt");
        assert_eq!(
            keep_both(Path::new("/d/a.txt"), false, taken),
            PathBuf::from("/d/a (3).txt")
        );
        assert_eq!(
            keep_both(Path::new("/d/photos"), true, |_| false),
            PathBuf::from("/d/photos (2)")
        );
        assert_eq!(
            keep_both(Path::new("/d/.env"), false, |_| false),
            PathBuf::from("/d/.env (2)")
        );
    }

    #[test]
    fn same_folder_like_explorer() {
        let p = Path::new("/d/report.docx");
        assert_eq!(
            same_folder_copy(p, false, "Copy", |_| false),
            PathBuf::from("/d/report - Copy.docx")
        );
        let taken = |q: &Path| q.ends_with("report - نسخة.docx");
        assert_eq!(
            same_folder_copy(p, false, "نسخة", taken),
            PathBuf::from("/d/report - نسخة (2).docx")
        );
    }

    #[test]
    fn partial_names_differ_by_source() {
        let a = partial_path(Path::new("/s/a.txt"), Path::new("/d/x.txt"));
        let b = partial_path(Path::new("/s/b.txt"), Path::new("/d/x.txt"));
        assert_ne!(a, b);
        assert_eq!(
            a,
            partial_path(Path::new("/s/a.txt"), Path::new("/d/x.txt"))
        );
    }
}
