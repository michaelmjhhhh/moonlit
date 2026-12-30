use std::path::{Path, PathBuf};

use gpui_kit::{App, Context, Global, Subscription, Window};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

use crate::theme::{self, Appearance};
use crate::workspace::LayoutMode;

const MACOS_CONFIG_SUBDIR: &str = "Library/Application Support/Moonlit";
const MACOS_CACHE_SUBDIR: &str = "Library/Caches/Moonlit";
const XDG_CONFIG_DIR: &str = "moonlit";
const XDG_CACHE_DIR: &str = "moonlit";
const LEGACY_MACOS_CONFIG_SUBDIR: &str = "Library/Application Support/Neon";
const LEGACY_XDG_CONFIG_DIR: &str = "neon";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    #[serde(deserialize_with = "deserialize_or_default")]
    pub(crate) appearance: Appearance,
    pub(crate) hide_note_previews: bool,
    pub(crate) editor: PaneTypography,
    pub(crate) preview: PaneTypography,
    pub(crate) line_numbers: bool,
    pub(crate) relative_line_numbers: bool,
    pub(crate) readable_line_length: bool,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub(crate) default_layout: LayoutMode,
    pub(crate) linting: bool,
    pub(crate) lint_issues: bool,
    pub(crate) lint_on_save: bool,
    pub(crate) attachments_in_assets: bool,
    pub(crate) vim_mode: bool,
    pub(crate) absolute_line_numbers_in_insert: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            hide_note_previews: false,
            editor: PaneTypography::default(),
            preview: PaneTypography::default(),
            line_numbers: false,
            relative_line_numbers: false,
            readable_line_length: false,
            default_layout: LayoutMode::default(),
            linting: true,
            lint_issues: false,
            lint_on_save: false,
            attachments_in_assets: true,
            vim_mode: false,
            absolute_line_numbers_in_insert: false,
        }
    }
}

fn deserialize_or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(T::deserialize(value).unwrap_or_default())
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct PaneTypography {
    pub(crate) font: Option<String>,
    pub(crate) size: Option<u32>,
}

struct SettingsFile {
    path: PathBuf,
    settings: Settings,
}

impl Global for SettingsFile {}

pub fn load(cx: &mut App) {
    let Some(path) = config_dir().map(|dir| dir.join("settings.json")) else {
        return;
    };
    let settings: Settings = read(&path);
    theme::restore_appearance(settings.appearance, cx);
    cx.set_global(SettingsFile { path, settings });
}

pub(crate) fn lint_config_path(cx: &App) -> Option<PathBuf> {
    let file = cx.try_global::<SettingsFile>()?;
    Some(file.path.parent()?.join("lint.toml"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LintSettings {
    pub(crate) enabled: bool,
    pub(crate) issues: bool,
    pub(crate) on_save: bool,
}

pub(crate) fn lint_settings(cx: &App) -> LintSettings {
    let settings = cx.try_global::<SettingsFile>().map(|file| &file.settings);
    let default = Settings::default();
    let settings = settings.unwrap_or(&default);
    LintSettings {
        enabled: settings.linting,
        issues: settings.lint_issues,
        on_save: settings.lint_on_save,
    }
}

pub(crate) fn attachments_in_assets(cx: &App) -> bool {
    cx.try_global::<SettingsFile>()
        .map_or(Settings::default().attachments_in_assets, |file| {
            file.settings.attachments_in_assets
        })
}

pub(crate) fn hide_note_previews(cx: &App) -> bool {
    cx.try_global::<SettingsFile>()
        .is_some_and(|file| file.settings.hide_note_previews)
}

pub(crate) fn vim_mode(cx: &App) -> bool {
    cx.try_global::<SettingsFile>()
        .is_some_and(|file| file.settings.vim_mode)
}

pub(crate) fn absolute_line_numbers_in_insert(cx: &App) -> bool {
    cx.try_global::<SettingsFile>()
        .is_some_and(|file| file.settings.absolute_line_numbers_in_insert)
}

pub(crate) fn saved(cx: &App) -> Settings {
    cx.try_global::<SettingsFile>()
        .map(|file| file.settings.clone())
        .unwrap_or_default()
}

pub(crate) fn observe<T: 'static>(
    cx: &mut Context<T>,
    changed: impl FnMut(&mut T, &mut Context<T>) + 'static,
) -> Subscription {
    cx.observe_global::<SettingsFile>(changed)
}

pub(crate) fn observe_in<T: 'static>(
    window: &mut Window,
    cx: &mut Context<T>,
    changed: impl FnMut(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> Subscription {
    cx.observe_global_in::<SettingsFile>(window, changed)
}

pub(crate) fn update(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let _ = try_update(cx, change);
}

pub(crate) fn try_update(
    cx: &mut App,
    change: impl FnOnce(&mut Settings),
) -> std::io::Result<()> {
    if !cx.has_global::<SettingsFile>() {
        return Err(std::io::Error::other("Settings unavailable"));
    }
    cx.global_mut::<SettingsFile>().apply(change)
}

impl SettingsFile {
    fn apply(&mut self, change: impl FnOnce(&mut Settings)) -> std::io::Result<()> {
        let before = self.settings.clone();
        change(&mut self.settings);
        if self.settings == before {
            return Ok(());
        }
        write(&self.path, &self.settings).inspect_err(|error| {
            eprintln!("Couldn’t save settings to {}: {error}", self.path.display());
        })
    }
}

pub(crate) fn config_dir() -> Option<PathBuf> {
    let home = crate::workspace::home_dir();
    let (dir, legacy) = if cfg!(target_os = "macos") {
        let home = home?;
        (
            home.join(MACOS_CONFIG_SUBDIR),
            home.join(LEGACY_MACOS_CONFIG_SUBDIR),
        )
    } else {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| home.map(|home| home.join(".config")))?;
        (base.join(XDG_CONFIG_DIR), base.join(LEGACY_XDG_CONFIG_DIR))
    };
    migrate_legacy_dir(&legacy, &dir);
    Some(dir)
}

pub(crate) fn cache_dir() -> Option<PathBuf> {
    let home = crate::workspace::home_dir();
    if cfg!(target_os = "macos") {
        Some(home?.join(MACOS_CACHE_SUBDIR))
    } else {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| home.map(|home| home.join(".cache")))?;
        Some(base.join(XDG_CACHE_DIR))
    }
}

fn migrate_legacy_dir(legacy: &Path, current: &Path) {
    if !legacy.is_dir() {
        return;
    }
    if let Ok(metadata) = current.symlink_metadata()
        && (!metadata.is_dir() || std::fs::remove_dir(current).is_err())
    {
        return;
    }
    if std::fs::rename(legacy, current).is_ok() {
        return;
    }
    copy_legacy_dir(legacy, current);
}

fn copy_legacy_dir(legacy: &Path, current: &Path) {
    let entries = match std::fs::read_dir(legacy) {
        Ok(entries) => entries,
        Err(error) => {
            eprintln!(
                "Couldn’t read legacy settings in {}: {error}",
                legacy.display()
            );
            return;
        }
    };
    let Some(name) = current.file_name() else {
        return;
    };
    let staging = current.with_file_name(format!(
        "{}.migrating.{}",
        name.to_string_lossy(),
        std::process::id()
    ));
    if let Err(error) = std::fs::create_dir(&staging) {
        eprintln!("Couldn’t create {}: {error}", staging.display());
        return;
    }
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                eprintln!(
                    "Couldn’t read legacy settings in {}: {error}",
                    legacy.display()
                );
                let _ = std::fs::remove_dir_all(&staging);
                return;
            }
        };
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if let Err(error) = std::fs::copy(&path, staging.join(entry.file_name())) {
            eprintln!(
                "Couldn’t copy {} to {}: {error}",
                path.display(),
                staging.display()
            );
            let _ = std::fs::remove_dir_all(&staging);
            return;
        }
    }
    if let Err(error) = std::fs::rename(&staging, current) {
        eprintln!("Couldn’t move settings to {}: {error}", current.display());
        let _ = std::fs::remove_dir_all(&staging);
    }
}

pub(crate) fn read<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(text) = std::fs::read_to_string(path) else {
        return T::default();
    };
    serde_json::from_str(&text).unwrap_or_else(|error| {
        eprintln!("Ignoring {}: {error}", path.display());
        T::default()
    })
}

pub(crate) fn write(path: &Path, value: &impl Serialize) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_string_pretty(value).map_err(std::io::Error::other)?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, json)?;
    std::fs::rename(&temp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_config_dir_moves_to_new_dir() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("Neon");
        let current = dir.path().join("Moonlit");
        std::fs::create_dir(&legacy).unwrap();
        std::fs::write(legacy.join("settings.json"), "{}").unwrap();
        std::fs::write(legacy.join("lint.toml"), "").unwrap();
        migrate_legacy_dir(&legacy, &current);
        assert!(current.join("settings.json").is_file());
        assert!(current.join("lint.toml").is_file());
        assert!(!legacy.exists());
    }

    #[test]
    fn existing_config_dir_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("Neon");
        let current = dir.path().join("Moonlit");
        std::fs::create_dir(&legacy).unwrap();
        std::fs::create_dir(&current).unwrap();
        std::fs::write(legacy.join("settings.json"), "legacy").unwrap();
        std::fs::write(current.join("settings.json"), "current").unwrap();
        migrate_legacy_dir(&legacy, &current);
        assert_eq!(
            std::fs::read_to_string(current.join("settings.json")).unwrap(),
            "current"
        );
        assert!(legacy.is_dir());
    }

    #[test]
    fn empty_config_dir_receives_legacy_files() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("Neon");
        let current = dir.path().join("Moonlit");
        std::fs::create_dir(&legacy).unwrap();
        std::fs::create_dir(&current).unwrap();
        std::fs::write(legacy.join("settings.json"), "{}").unwrap();
        migrate_legacy_dir(&legacy, &current);
        assert_eq!(
            std::fs::read_to_string(current.join("settings.json")).unwrap(),
            "{}"
        );
        assert!(!legacy.exists());
    }

    #[test]
    fn fresh_install_leaves_config_dir_absent() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("Neon");
        let current = dir.path().join("Moonlit");
        migrate_legacy_dir(&legacy, &current);
        assert!(!current.exists());
    }

    #[test]
    fn copy_fallback_moves_files_into_new_dir() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("Neon");
        let current = dir.path().join("Moonlit");
        std::fs::create_dir(&legacy).unwrap();
        std::fs::write(legacy.join("settings.json"), "{}").unwrap();
        std::fs::create_dir(legacy.join("nested")).unwrap();
        copy_legacy_dir(&legacy, &current);
        assert_eq!(
            std::fs::read_to_string(current.join("settings.json")).unwrap(),
            "{}"
        );
        assert!(!current.join("nested").exists());
        assert!(legacy.is_dir());
        assert!(!dir.path().read_dir().unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains("migrating")
        }));
    }

    #[test]
    fn failed_save_keeps_note_previews_hidden_in_memory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        write(&path, &Settings::default()).unwrap();
        std::fs::create_dir(path.with_extension("json.tmp")).unwrap();
        let mut file = SettingsFile {
            path,
            settings: Settings::default(),
        };

        let result = file.apply(|settings| settings.hide_note_previews = true);
        assert!(result.is_err());
        assert!(file.settings.hide_note_previews);
        assert!(!read::<Settings>(&file.path).hide_note_previews);
    }

    #[test]
    fn settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/settings.json");
        let settings = Settings {
            appearance: Appearance::Dark,
            hide_note_previews: true,
            editor: PaneTypography {
                font: Some("Menlo".into()),
                size: Some(18),
            },
            preview: PaneTypography::default(),
            line_numbers: true,
            relative_line_numbers: true,
            readable_line_length: true,
            default_layout: LayoutMode::Preview,
            linting: false,
            lint_issues: true,
            lint_on_save: true,
            attachments_in_assets: false,
            vim_mode: true,
            absolute_line_numbers_in_insert: true,
        };
        write(&path, &settings).unwrap();
        assert_eq!(read::<Settings>(&path), settings);
    }

    #[test]
    fn missing_or_invalid_files_use_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert_eq!(read::<Settings>(&path), Settings::default());
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(read::<Settings>(&path), Settings::default());
        std::fs::write(&path, r#"{"preview": {"size": 20}}"#).unwrap();
        let settings: Settings = read(&path);
        assert_eq!(settings.preview.size, Some(20));
        assert!(settings.linting);
        assert!(settings.attachments_in_assets);
        assert!(!settings.line_numbers);
        assert!(!settings.relative_line_numbers);
        assert!(!settings.readable_line_length);
        assert!(!settings.vim_mode);
        assert!(!settings.absolute_line_numbers_in_insert);
        assert_eq!(settings.default_layout, LayoutMode::Split);
        std::fs::write(&path, r#"{"default_layout": "editor"}"#).unwrap();
        let settings: Settings = read(&path);
        assert_eq!(settings.default_layout, LayoutMode::Editor);
    }

    #[test]
    fn unknown_choices_keep_the_other_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{"appearance": "sepia", "default_layout": "zen", "line_numbers": true}"#,
        )
        .unwrap();
        let settings: Settings = read(&path);
        assert_eq!(settings.appearance, Appearance::default());
        assert_eq!(settings.default_layout, LayoutMode::default());
        assert!(settings.line_numbers);
    }
}
