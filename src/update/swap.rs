//! Locates an installed exe and any leftover `.old*`/`.new` swap files belonging to it for clean uninstall.
//! Also a test target (std only).
use std::{fs, path::{Path, PathBuf}};

fn with_ext(p: &Path, ext: &str) -> PathBuf {
    PathBuf::from(format!("{}.{ext}", p.display()))
}

fn positive_decimal(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit())
}

fn olds(dst: &Path) -> Vec<(u64, PathBuf)> {
    let (Some(dir), Some(name)) = (dst.parent(), dst.file_name()) else { return vec![] };
    let prefix = format!("{}.old", name.to_string_lossy()).to_lowercase();
    let mut v: Vec<(u64, PathBuf)> = fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
        let n = e.file_name().to_string_lossy().to_lowercase();
        let t = n.strip_prefix(&prefix)?;
        if (!t.is_empty() && !positive_decimal(t)) || !e.file_type().ok()?.is_file() { return None; }
        Some((if t.is_empty() { 0 } else { t.parse().ok()? }, e.path()))
    }).collect();
    v.sort();
    v
}

/// Uninstall must remove backups before the live exe, or a stray recovery could bring it back.
pub(crate) fn target_files(t: &Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = olds(t).into_iter().map(|(_, p)| p).collect();
    files.extend([with_ext(t, "new"), t.to_owned()].into_iter().filter(|p| p.is_file()));
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl std::ops::Deref for Dir {
        type Target = Path;
        fn deref(&self) -> &Path { &self.0 }
    }
    impl Drop for Dir {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    fn dir(n: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("nativebar-swap-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    #[test]
    fn uninstall_includes_only_our_swap_files_before_the_live_exe() {
        let d = dir("uninstall");
        let t = d.join("app.exe");
        for n in ["app.exe.old01", "app.exe.old.notes", "other.exe.new"] { fs::write(d.join(n), n).unwrap(); }
        assert!(target_files(&t).is_empty());
        let files = ["app.exe.old", "app.exe.old123", "app.exe.new", "app.exe"].map(|n| d.join(n));
        for p in &files[..3] { fs::write(p, b"backup").unwrap(); }
        assert_eq!(target_files(&t), files[..3]);
        fs::write(&t, b"installed").unwrap();
        assert_eq!(target_files(&t), files);
    }
}
