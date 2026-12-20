use std::path::PathBuf;

use gpui_kit::{App, Global};
use serde::{Deserialize, Serialize};

use crate::settings_file;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub folder: Option<PathBuf>,
    pub file: Option<PathBuf>,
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
    session: Session,
}

impl Global for SessionFile {}

pub fn load(cx: &mut App) {
    let Some(path) = settings_file::config_dir().map(|dir| dir.join("session.json")) else {
        return;
    };
    let session = settings_file::read(&path);
    cx.set_global(SessionFile { path, session });
}

pub fn saved(cx: &App) -> Session {
    cx.try_global::<SessionFile>()
        .map(|file| file.session.clone())
        .unwrap_or_default()
}

pub(crate) fn remember(session: Session, cx: &mut App) {
    if !cx.has_global::<SessionFile>() {
        return;
    }
    let file = cx.global_mut::<SessionFile>();
    if file.session == session {
        return;
    }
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
        let session = Session {
            folder: Some(dir.path().join("notes")),
            file: Some(dir.path().join("notes/today.md")),
        };
        settings_file::write(&path, &session).unwrap();
        assert_eq!(settings_file::read::<Session>(&path), session);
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
