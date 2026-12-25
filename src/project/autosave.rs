use crate::project::model::Project;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub struct AutosaveManager {
    last_autosave: Instant,
    interval: Duration,
    autosave_path: PathBuf,
    session_lock_path: PathBuf,
}

impl Default for AutosaveManager {
    fn default() -> Self {
        Self::new(Duration::from_secs(60))
    }
}

impl AutosaveManager {
    pub fn new(interval: Duration) -> Self {
        let base_dir = if let Ok(local) = std::env::var("LOCALAPPDATA") {
            PathBuf::from(local).join("FrameForge")
        } else {
            PathBuf::from(".")
        };
        let autosave_path = base_dir.join("autosave.ffproj");
        let session_lock_path = base_dir.join("session.active");

        Self {
            last_autosave: Instant::now(),
            interval,
            autosave_path,
            session_lock_path,
        }
    }

    pub fn set_interval(&mut self, secs: u64) {
        self.interval = Duration::from_secs(secs.max(10));
    }

    pub fn mark_session_started(&self) {
        if let Some(parent) = self.session_lock_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&self.session_lock_path, format!("{}", std::process::id()));
    }

    pub fn mark_session_clean_exit(&self) {
        let _ = std::fs::remove_file(&self.session_lock_path);
        let _ = std::fs::remove_file(&self.autosave_path);
    }

    pub fn check_and_save(&mut self, project: &Project) -> bool {
        if self.last_autosave.elapsed() >= self.interval {
            let ok = self.save_snapshot(project).is_ok();
            self.last_autosave = Instant::now();
            return ok;
        }
        false
    }

    pub fn save_snapshot(&self, project: &Project) -> Result<(), std::io::Error> {
        if let Some(parent) = self.autosave_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(project)
            .map_err(std::io::Error::other)?;
        std::fs::write(&self.autosave_path, json)
    }

    pub fn has_recovery_data(&self) -> bool {
        self.autosave_path.exists() && self.session_lock_path.exists()
    }

    pub fn load_recovery(&self) -> Option<Project> {
        if self.autosave_path.exists() {
            if let Ok(data) = std::fs::read_to_string(&self.autosave_path) {
                if let Ok(project) = serde_json::from_str::<Project>(&data) {
                    return Some(project);
                }
            }
        }
        None
    }

    pub fn clear_recovery(&self) {
        let _ = std::fs::remove_file(&self.autosave_path);
    }
}

pub fn save_project_to_file(project: &Project, path: &Path) -> Result<(), std::io::Error> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let json = serde_json::to_string_pretty(project)
        .map_err(std::io::Error::other)?;
    std::fs::write(path, json)
}

pub fn load_project_from_file(path: &Path) -> Result<Project, std::io::Error> {
    let data = std::fs::read_to_string(path)?;
    let mut project: Project = serde_json::from_str(&data)
        .map_err(std::io::Error::other)?;
    if project.version == 0 {
        project.version = 1;
    }
    Ok(project)
}

pub fn find_missing_media_ids(project: &Project) -> Vec<String> {
    project
        .media
        .iter()
        .filter(|m| !m.path.exists())
        .map(|m| m.id.clone())
        .collect()
}
