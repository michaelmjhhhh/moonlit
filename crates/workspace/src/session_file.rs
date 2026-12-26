use std::path::{Path, PathBuf};

use gpui_kit::{App, Global};
use serde::{Deserialize, Serialize};

use crate::folder::renamed_path;
use crate::settings_file;

const MAX_FOLDER_FILES: usize = 64;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub folder: Option<PathBuf>,
    pub file: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct FolderFile {
    folder: PathBuf,
    file: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct StoredSession {
    folder: Option<PathBuf>,
    file: Option<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    folder_files: Vec<FolderFile>,
}

impl StoredSession {
    fn session(&self) -> Session {
        Session {
            folder: self.folder.clone(),
            file: self.file.clone(),
        }
    }

    fn record_folder_file(&mut self, folder: &Path, file: &Path) {
        if !file.starts_with(folder) {
            return;
        }
        self.folder_files.retain(|entry| entry.folder != folder);
        self.folder_files.insert(
            0,
            FolderFile {
                folder: folder.to_path_buf(),
                file: file.to_path_buf(),
            },
        );
        self.folder_files.truncate(MAX_FOLDER_FILES);
    }

    fn record(&mut self, session: Session) {
        self.folder = session.folder;
        self.file = session.file;
        if let (Some(folder), Some(file)) = (self.folder.clone(), self.file.clone()) {
            self.record_folder_file(&folder, &file);
        }
    }

    fn folder_files_snapshot(&self) -> Vec<(PathBuf, PathBuf)> {
        let mut files: Vec<(PathBuf, PathBuf)> = self
            .folder_files
            .iter()
            .map(|entry| (entry.folder.clone(), entry.file.clone()))
            .collect();
        if let (Some(folder), Some(file)) = (&self.folder, &self.file)
            && file.starts_with(folder)
            && !files.iter().any(|(saved_folder, _)| saved_folder == folder)
        {
            files.push((folder.clone(), file.clone()));
        }
        files
    }

    fn rename(&mut self, from: &Path, to: &Path) {
        if let Some(folder) = self
            .folder
            .as_deref()
            .and_then(|path| renamed_path(path, from, to))
        {
            self.folder = Some(folder);
        }
        if let Some(file) = self
            .file
            .as_deref()
            .and_then(|path| renamed_path(path, from, to))
        {
            self.file = Some(file);
        }
        let renamed_folders: Vec<PathBuf> = self
            .folder_files
            .iter()
            .filter_map(|entry| renamed_path(&entry.folder, from, to))
            .collect();
        if !renamed_folders.is_empty() {
            self.folder_files.retain(|entry| {
                renamed_path(&entry.folder, from, to).is_some()
                    || !renamed_folders.contains(&entry.folder)
            });
        }
        for entry in &mut self.folder_files {
            if let Some(folder) = renamed_path(&entry.folder, from, to) {
                entry.folder = folder;
            }
            if let Some(file) = renamed_path(&entry.file, from, to) {
                entry.file = file;
            }
        }
    }

    fn forget_file(&mut self, path: &Path) {
        self.folder_files
            .retain(|entry| !entry.file.starts_with(path));
        if self
            .file
            .as_deref()
            .is_some_and(|file| file.starts_with(path))
        {
            self.file = None;
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum LastFile {
    None,
    Found(PathBuf),
    Missing(PathBuf),
}

pub(crate) fn resolve_last_file(folder: &Path, saved: &[(PathBuf, PathBuf)]) -> LastFile {
    let Some((_, file)) = saved
        .iter()
        .find(|(saved_folder, _)| saved_folder == folder)
    else {
        return LastFile::None;
    };
    if !file.is_file() {
        return LastFile::Missing(file.clone());
    }
    match std::fs::canonicalize(file) {
        Ok(canonical) if canonical.starts_with(folder) => LastFile::Found(canonical),
        _ => LastFile::Missing(file.clone()),
    }
}

pub(crate) enum InitialPath {
    Requested(PathBuf),
    SavedFolder(PathBuf),
    SavedFile(PathBuf),
}

#[derive(Debug, PartialEq)]
pub(crate) enum ResolvedPath {
    Folder(PathBuf),
    File(PathBuf),
}

impl InitialPath {
    pub(crate) fn resolve(self) -> Option<ResolvedPath> {
        use ResolvedPath::{File, Folder};
        match self {
            Self::SavedFolder(path) => path.is_dir().then_some(Folder(path)),
            Self::SavedFile(path) => path.is_file().then_some(File(path)),
            Self::Requested(path) if path.is_dir() => Some(Folder(path)),
            Self::Requested(path) => Some(File(path)),
        }
    }
}

struct SessionFile {
    path: PathBuf,
    session: StoredSession,
}

impl Global for SessionFile {}

pub fn load(cx: &mut App) {
    let Some(path) = settings_file::config_dir().map(|dir| dir.join("session.json")) else {
        return;
    };
    let session = settings_file::read(&path);
    cx.set_global(SessionFile { path, session });
}

pub(crate) fn first_launch(cx: &App) -> bool {
    let Some(dir) = cx
        .try_global::<SessionFile>()
        .and_then(|file| file.path.parent())
    else {
        return false;
    };
    !dir.exists() && std::fs::create_dir_all(dir).is_ok()
}

pub fn saved(cx: &App) -> Session {
    cx.try_global::<SessionFile>()
        .map(|file| file.session.session())
        .unwrap_or_default()
}

pub(crate) fn folder_files(cx: &App) -> Vec<(PathBuf, PathBuf)> {
    cx.try_global::<SessionFile>()
        .map(|file| file.session.folder_files_snapshot())
        .unwrap_or_default()
}

pub(crate) fn remember(session: Session, cx: &mut App) {
    update(cx, |stored| stored.record(session));
}

pub(crate) fn remember_folder_file(folder: &Path, file: &Path, cx: &mut App) {
    update(cx, |stored| stored.record_folder_file(folder, file));
}

pub(crate) fn rename(from: &Path, to: &Path, cx: &mut App) {
    update(cx, |stored| stored.rename(from, to));
}

pub(crate) fn forget_file(path: &Path, cx: &mut App) {
    update(cx, |stored| stored.forget_file(path));
}

fn update(cx: &mut App, change: impl FnOnce(&mut StoredSession)) {
    let Some(file) = cx.try_global::<SessionFile>() else {
        return;
    };
    let mut session = file.session.clone();
    change(&mut session);
    if session == file.session {
        return;
    }
    let file = cx.global_mut::<SessionFile>();
    file.session = session;
    if let Err(error) = settings_file::write(&file.path, &file.session) {
        eprintln!(
            "Couldn’t save the session to {}: {error}",
            file.path.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        let mut stored = StoredSession::default();
        stored.record(Session {
            folder: Some(dir.path().join("notes")),
            file: Some(dir.path().join("notes/today.md")),
        });
        settings_file::write(&path, &stored).unwrap();
        assert_eq!(settings_file::read::<StoredSession>(&path), stored);
    }

    #[test]
    fn records_last_file_only_when_inside_folder_and_bounds_history() {
        let mut stored = StoredSession::default();
        stored.record(Session {
            folder: Some(PathBuf::from("/fake/a")),
            file: Some(PathBuf::from("/fake/a/first.md")),
        });
        stored.record(Session {
            folder: Some(PathBuf::from("/fake/a")),
            file: Some(PathBuf::from("/fake/b/outside.md")),
        });
        stored.record(Session {
            folder: Some(PathBuf::from("/fake/a")),
            file: None,
        });
        assert_eq!(
            stored.folder_files_snapshot(),
            vec![(PathBuf::from("/fake/a"), PathBuf::from("/fake/a/first.md"))]
        );

        for ix in 0..(MAX_FOLDER_FILES + 5) {
            let folder = PathBuf::from(format!("/fake/folder-{ix}"));
            let file = folder.join("note.md");
            stored.record(Session {
                folder: Some(folder),
                file: Some(file),
            });
        }
        assert_eq!(stored.folder_files.len(), MAX_FOLDER_FILES);
        assert_eq!(
            stored.folder_files[0].folder,
            PathBuf::from(format!("/fake/folder-{}", MAX_FOLDER_FILES + 4))
        );
    }

    #[test]
    fn renames_and_forgets_remembered_folder_files() {
        let mut stored = StoredSession::default();
        stored.record(Session {
            folder: Some(PathBuf::from("/fake/work")),
            file: Some(PathBuf::from("/fake/work/docs/plan.md")),
        });
        stored.record(Session {
            folder: Some(PathBuf::from("/fake/notes")),
            file: Some(PathBuf::from("/fake/notes/today.md")),
        });

        stored.rename(Path::new("/fake/work/docs"), Path::new("/fake/work/specs"));
        assert_eq!(
            stored.folder_files_snapshot(),
            vec![
                (
                    PathBuf::from("/fake/notes"),
                    PathBuf::from("/fake/notes/today.md")
                ),
                (
                    PathBuf::from("/fake/work"),
                    PathBuf::from("/fake/work/specs/plan.md")
                ),
            ]
        );

        stored.forget_file(Path::new("/fake/work/specs"));
        assert_eq!(
            stored.folder_files_snapshot(),
            vec![(
                PathBuf::from("/fake/notes"),
                PathBuf::from("/fake/notes/today.md")
            )]
        );
    }

    #[test]
    fn renaming_a_folder_replaces_stale_colliding_entries() {
        let mut stored = StoredSession::default();
        stored.record(Session {
            folder: Some(PathBuf::from("/fake/sub")),
            file: Some(PathBuf::from("/fake/sub/live.md")),
        });
        stored.record(Session {
            folder: Some(PathBuf::from("/fake/old")),
            file: Some(PathBuf::from("/fake/old/stale.md")),
        });

        stored.rename(Path::new("/fake/sub"), Path::new("/fake/old"));
        assert_eq!(
            stored.folder_files_snapshot(),
            vec![(
                PathBuf::from("/fake/old"),
                PathBuf::from("/fake/old/live.md")
            )]
        );
    }

    #[test]
    fn reads_legacy_session_json_without_folder_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        std::fs::write(
            &path,
            r#"{"folder":"/fake/notes","file":"/fake/notes/today.md"}"#,
        )
        .unwrap();
        let stored: StoredSession = settings_file::read(&path);
        assert_eq!(
            stored.folder_files_snapshot(),
            vec![(
                PathBuf::from("/fake/notes"),
                PathBuf::from("/fake/notes/today.md")
            )]
        );
    }

    #[test]
    fn resolves_existing_and_missing_last_files() {
        let dir = tempfile::tempdir().unwrap();
        let folder = std::fs::canonicalize(dir.path()).unwrap().join("notes");
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("today.md");
        std::fs::write(&file, "# Today").unwrap();
        let saved = vec![(folder.clone(), file.clone())];

        assert_eq!(
            resolve_last_file(&folder, &saved),
            LastFile::Found(file.clone())
        );
        assert_eq!(
            resolve_last_file(Path::new("/fake/other"), &saved),
            LastFile::None
        );

        std::fs::remove_file(&file).unwrap();
        assert_eq!(resolve_last_file(&folder, &saved), LastFile::Missing(file));
    }

    #[test]
    fn skips_paths_that_no_longer_exist() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("notes");
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("today.md");
        std::fs::write(&file, "# Today").unwrap();

        use InitialPath::{Requested, SavedFile, SavedFolder};
        use ResolvedPath::{File, Folder};
        assert_eq!(
            SavedFolder(folder.clone()).resolve(),
            Some(Folder(folder.clone()))
        );
        assert_eq!(SavedFile(file.clone()).resolve(), Some(File(file.clone())));
        assert_eq!(
            Requested(folder.clone()).resolve(),
            Some(Folder(folder.clone()))
        );
        assert_eq!(SavedFile(folder.clone()).resolve(), None);
        assert_eq!(SavedFolder(file.clone()).resolve(), None);

        std::fs::remove_file(&file).unwrap();
        assert_eq!(SavedFile(file.clone()).resolve(), None);
        assert_eq!(Requested(file.clone()).resolve(), Some(File(file)));

        std::fs::remove_dir(&folder).unwrap();
        assert_eq!(SavedFolder(folder).resolve(), None);
    }
}
