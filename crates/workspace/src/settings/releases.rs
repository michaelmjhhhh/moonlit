use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui_kit::{App, Global, SharedString};
use pulldown_cmark::{Event, Parser};
use serde::{Deserialize, Serialize};

use crate::settings_file;

const CACHE_FILE_NAME: &str = "release_notes.json";
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    published_at: Option<String>,
    prerelease: bool,
    draft: bool,
    body: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Notes {
    pub title: SharedString,
    pub date: SharedString,
    pub points: Vec<SharedString>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct CachedNotes {
    title: String,
    date: String,
    points: Vec<String>,
}

impl From<&Notes> for CachedNotes {
    fn from(notes: &Notes) -> Self {
        Self {
            title: notes.title.to_string(),
            date: notes.date.to_string(),
            points: notes.points.iter().map(ToString::to_string).collect(),
        }
    }
}

impl From<CachedNotes> for Notes {
    fn from(cached: CachedNotes) -> Self {
        Self {
            title: cached.title.into(),
            date: cached.date.into(),
            points: cached.points.into_iter().map(SharedString::from).collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ReleaseCache {
    app_version: String,
    releases: Vec<CachedNotes>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CacheState {
    Fresh(Vec<Notes>),
    Stale(Vec<Notes>),
    Miss,
}

struct SessionReleaseNotes(Vec<Notes>);

impl Global for SessionReleaseNotes {}

pub(super) fn cached_in_memory(cx: &App) -> Option<Vec<Notes>> {
    cx.try_global::<SessionReleaseNotes>()
        .map(|cache| cache.0.clone())
}

pub(super) fn remember_in_memory(notes: &[Notes], cx: &mut App) {
    cx.set_global(SessionReleaseNotes(notes.to_vec()));
}

pub(super) fn load_cache(current_version: &str) -> CacheState {
    let Some(path) = cache_path() else {
        return CacheState::Miss;
    };
    load_cache_from(&path, current_version)
}

pub(super) fn fetch_and_cache(current_version: &str) -> Option<Vec<Notes>> {
    let output = Command::new("/usr/bin/curl")
        .args([
            "-q",
            "--fail",
            "--silent",
            "--max-time",
            "10",
            "--max-filesize",
            "2097152",
            "--user-agent",
            "Moonlit",
            "https://api.github.com/repos/michaelmjhhhh/moonlit/releases?per_page=10",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let (latest_version, notes) = parse_releases(&output.stdout)?;
    if !notes.is_empty()
        && let Some(path) = cache_path()
    {
        let cached_version = cache_version_for(current_version, latest_version.as_deref());
        if let Err(error) = write_cache_to(&path, &cached_version, &notes) {
            eprintln!(
                "Couldn’t save release notes cache to {}: {error}",
                path.display()
            );
        }
    }
    Some(notes)
}

fn cache_path() -> Option<PathBuf> {
    settings_file::cache_dir().map(|dir| dir.join(CACHE_FILE_NAME))
}

fn load_cache_from(path: &Path, current_version: &str) -> CacheState {
    let Ok(text) = std::fs::read_to_string(path) else {
        return CacheState::Miss;
    };
    let Ok(cache) = serde_json::from_str::<ReleaseCache>(&text) else {
        return CacheState::Miss;
    };
    if cache.releases.is_empty() {
        return CacheState::Miss;
    }
    let notes: Vec<Notes> = cache.releases.into_iter().map(Notes::from).collect();
    if cache.app_version == current_version {
        CacheState::Fresh(notes)
    } else {
        CacheState::Stale(notes)
    }
}

fn write_cache_to(path: &Path, app_version: &str, notes: &[Notes]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let cache = ReleaseCache {
        app_version: app_version.to_owned(),
        releases: notes.iter().map(CachedNotes::from).collect(),
    };
    let json = serde_json::to_string_pretty(&cache).map_err(std::io::Error::other)?;
    let temp = path.with_extension(format!(
        "json.{}.{}.tmp",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    if let Err(error) = std::fs::write(&temp, json) {
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }
    if let Err(error) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}

fn parse_releases(payload: &[u8]) -> Option<(Option<String>, Vec<Notes>)> {
    let mut releases: Vec<Release> = serde_json::from_slice(payload).ok()?;
    releases.retain(|r| !r.draft && !r.prerelease && r.published_at.is_some());
    releases.sort_by(|a, b| b.published_at.cmp(&a.published_at));
    let latest_version = releases
        .iter()
        .map(|release| {
            release
                .tag_name
                .strip_prefix('v')
                .unwrap_or(&release.tag_name)
        })
        .max_by(|a, b| parse_version(a).cmp(&parse_version(b)))
        .map(ToOwned::to_owned);
    let notes = releases
        .into_iter()
        .take(3)
        .map(|release| {
            let version = release
                .tag_name
                .strip_prefix('v')
                .unwrap_or(&release.tag_name);
            let published = release.published_at.unwrap_or_default();
            Notes {
                title: format!("Moonlit {version}").into(),
                date: published
                    .split('T')
                    .next()
                    .unwrap_or_default()
                    .to_owned()
                    .into(),
                points: highlights(release.body.as_deref().unwrap_or_default()),
            }
        })
        .collect();
    Some((latest_version, notes))
}

fn cache_version_for(current_version: &str, latest_fetched: Option<&str>) -> String {
    let Some(latest) = latest_fetched else {
        return current_version.to_owned();
    };
    match (parse_version(latest), parse_version(current_version)) {
        (Some(latest_num), Some(current_num)) if latest_num < current_num => latest.to_owned(),
        _ => current_version.to_owned(),
    }
}

fn parse_version(version: &str) -> Option<(u64, u64, u64)> {
    let trimmed = version.trim();
    let core = trimmed
        .strip_prefix('v')
        .unwrap_or(trimmed)
        .split(['-', '+'])
        .next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn highlights(body: &str) -> Vec<SharedString> {
    let mut featured = Vec::new();
    let mut items = Vec::new();
    let mut group = "";
    for line in body.lines().map(str::trim) {
        if line.starts_with("## ") {
            break;
        }
        if let Some(heading) = line.strip_prefix("### ") {
            group = heading;
        } else if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            if group == "Highlights" {
                featured.push(item);
            } else {
                items.push((group, item));
            }
        }
    }
    if featured.is_empty() {
        items.sort_by_key(|(group, _)| match *group {
            "Security" => 0,
            "Added" | "Fixed" | "Performance" => 1,
            _ => 2,
        });
        featured.extend(items.into_iter().map(|(_, item)| item));
    }
    featured
        .into_iter()
        .map(|item| {
            Parser::new(item)
                .filter_map(|event| match event {
                    Event::Text(text) | Event::Code(text) => Some(text.into_string()),
                    _ => None,
                })
                .collect::<String>()
        })
        .filter(|text| !text.trim().is_empty())
        .take(3)
        .map(SharedString::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_notes() -> Vec<Notes> {
        vec![Notes {
            title: "Moonlit 0.39.0".into(),
            date: "2026-12-29".into(),
            points: vec!["First highlight".into(), "Second highlight".into()],
        }]
    }

    #[test]
    fn cache_roundtrip_hits_same_version_and_marks_upgrade_stale() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("release_notes.json");
        let notes = sample_notes();

        assert_eq!(load_cache_from(&path, "0.39.0"), CacheState::Miss);

        write_cache_to(&path, "0.39.0", &notes).unwrap();
        assert_eq!(
            load_cache_from(&path, "0.39.0"),
            CacheState::Fresh(notes.clone())
        );
        assert_eq!(load_cache_from(&path, "0.40.0"), CacheState::Stale(notes));
    }

    #[test]
    fn invalid_or_empty_cache_is_treated_as_miss() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("release_notes.json");

        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(load_cache_from(&path, "0.39.0"), CacheState::Miss);

        std::fs::write(&path, r#"{"app_version":"0.39.0","releases":[]}"#).unwrap();
        assert_eq!(load_cache_from(&path, "0.39.0"), CacheState::Miss);
    }

    #[test]
    fn cache_version_only_seals_current_when_published() {
        assert_eq!(cache_version_for("0.39.0", Some("0.39.0")), "0.39.0");
        assert_eq!(cache_version_for("0.38.0", Some("0.39.0")), "0.38.0");
        assert_eq!(cache_version_for("0.40.0", Some("0.39.0")), "0.39.0");
        assert_eq!(cache_version_for("0.40.0", Some("v0.40.0")), "0.40.0");
        assert_eq!(cache_version_for("0.40.0", None), "0.40.0");
    }

    #[test]
    fn parses_releases_and_extracts_curated_highlights() {
        let payload = br####"[
            {
                "tag_name": "v0.40.0-beta.1",
                "published_at": "2026-12-30T00:00:00Z",
                "prerelease": true,
                "draft": false,
                "body": "### Highlights\n- Beta item"
            },
            {
                "tag_name": "v0.39.0",
                "published_at": "2026-12-29T12:00:00Z",
                "prerelease": false,
                "draft": false,
                "body": "### Highlights\n- Use `/drawing` in notes.\n- Refined **Quick Open**.\n\n### Added\n- Ignored because highlights exist."
            },
            {
                "tag_name": "v0.38.0",
                "published_at": "2026-12-28T12:00:00Z",
                "prerelease": false,
                "draft": false,
                "body": "### Changed\n- Minor tweak\n### Security\n- Fix path check"
            },
            {
                "tag_name": "v0.37.1",
                "published_at": "2026-12-30T12:00:00Z",
                "prerelease": false,
                "draft": false,
                "body": "### Fixed\n- Backport fix"
            },
            {
                "tag_name": "v0.37.0",
                "published_at": "2026-12-27T12:00:00Z",
                "prerelease": false,
                "draft": true,
                "body": "### Highlights\n- Draft"
            }
        ]"####;

        let (latest, notes) = parse_releases(payload).unwrap();
        assert_eq!(latest.as_deref(), Some("0.39.0"));
        assert_eq!(notes.len(), 3);
        assert_eq!(notes[0].title.as_ref(), "Moonlit 0.37.1");
        assert_eq!(notes[1].title.as_ref(), "Moonlit 0.39.0");
        assert_eq!(notes[1].date.as_ref(), "2026-12-29");
        assert_eq!(
            notes[1].points,
            vec![
                SharedString::from("Use /drawing in notes."),
                SharedString::from("Refined Quick Open."),
            ]
        );
        assert_eq!(notes[2].title.as_ref(), "Moonlit 0.38.0");
        assert_eq!(
            notes[2].points,
            vec![
                SharedString::from("Fix path check"),
                SharedString::from("Minor tweak"),
            ]
        );
    }
}
