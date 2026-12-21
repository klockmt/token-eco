//! State on disk: one JSON file per repository and one per session.
//! shortcut: session files (about 1 KB) are never cleaned up; add a sweep if the folder grows.
use crate::guard::TurnFailures;
use crate::hash::fnv1a_hex;
use crate::prune::RepoUsage;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionState {
    /// Decided on the first prompt and kept: changing the tools of a running or
    /// resumed session would make the provider write its whole history to the cache again.
    pub dropped: Vec<String>,
    pub turn: TurnFailures,
}

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Held until dropped: several OpenCode processes can work in one repository.
    pub fn lock(&self) -> Result<File, String> {
        let path = self.dir.join("lock");
        fs::create_dir_all(&self.dir).map_err(|e| failed("create", &self.dir, e))?;
        let file = File::create(&path).map_err(|e| failed("create", &path, e))?;
        file.lock().map_err(|e| failed("lock", &path, e))?;
        Ok(file)
    }

    pub fn load_repo(&self, dir: &Path) -> Result<RepoUsage, String> {
        Ok(load(&self.repo_file(dir))?.unwrap_or_default())
    }

    pub fn save_repo(&self, dir: &Path, usage: &RepoUsage) -> Result<(), String> {
        save(&self.repo_file(dir), usage)
    }

    /// None when the session has not been seen before.
    pub fn load_session(&self, id: &str) -> Result<Option<SessionState>, String> {
        load(&self.session_file(id))
    }

    pub fn save_session(&self, id: &str, state: &SessionState) -> Result<(), String> {
        save(&self.session_file(id), state)
    }

    fn repo_file(&self, dir: &Path) -> PathBuf {
        let key = fnv1a_hex(&repo_root(dir).to_string_lossy());
        self.dir.join("repos").join(format!("{key}.json"))
    }

    fn session_file(&self, id: &str) -> PathBuf {
        self.dir
            .join("sessions")
            .join(format!("{}.json", fnv1a_hex(id)))
    }
}

/// The closest folder up from dir that holds .git, so subfolders share one
/// history; dir itself outside a repository.
fn repo_root(dir: &Path) -> &Path {
    dir.ancestors()
        .find(|folder| folder.join(".git").exists())
        .unwrap_or(dir)
}

fn failed(action: &str, path: &Path, error: impl std::fmt::Display) -> String {
    format!("cannot {action} {}: {error}", path.display())
}

fn load<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(failed("read", path, e)),
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|e| failed("parse", path, e))
}

/// Writes beside the file and renames, so a killed process never leaves half a file.
fn save<T: Serialize>(path: &Path, state: &T) -> Result<(), String> {
    let folder = path.parent().unwrap_or(Path::new("."));
    let draft = path.with_extension("tmp");
    let text = serde_json::to_string(state).map_err(|e| failed("encode", path, e))?;
    fs::create_dir_all(folder).map_err(|e| failed("create", folder, e))?;
    fs::write(&draft, text).map_err(|e| failed("write", &draft, e))?;
    fs::rename(&draft, path).map_err(|e| failed("replace", path, e))
}
