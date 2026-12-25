use std::path::{Path, PathBuf};

pub struct MediaCache {
    pub root: PathBuf,
    pub max_size_bytes: u64,
}

impl MediaCache {
    pub fn new(root: PathBuf, max_size_gb: u32) -> Self {
        let _ = std::fs::create_dir_all(&root);
        Self {
            root,
            max_size_bytes: (max_size_gb as u64) * 1024 * 1024 * 1024,
        }
    }

    pub fn current_size_bytes(&self) -> u64 {
        dir_size_recursive(&self.root)
    }

    pub fn evict_if_needed(&self) {
        let current = self.current_size_bytes();
        if current > self.max_size_bytes {
            let mut files = Vec::new();
            collect_files_recursive(&self.root, &mut files);
            files.sort_by_key(|f| f.1);
            let target = (self.max_size_bytes * 8) / 10;
            let mut size = current;
            for (path, _, file_len) in files {
                if std::fs::remove_file(&path).is_ok() {
                    size = size.saturating_sub(file_len);
                    if size <= target {
                        break;
                    }
                }
            }
        }
    }
}

fn dir_size_recursive(dir: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    total += meta.len();
                } else if meta.is_dir() {
                    total += dir_size_recursive(&path);
                }
            }
        }
    }
    total
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<(PathBuf, std::time::SystemTime, u64)>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    let modified = meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                    out.push((path, modified, meta.len()));
                } else if meta.is_dir() {
                    collect_files_recursive(&path, out);
                }
            }
        }
    }
}
