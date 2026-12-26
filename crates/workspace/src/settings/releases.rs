use std::process::Command;

use gpui_kit::SharedString;
use pulldown_cmark::{Event, Parser};
use serde::Deserialize;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    published_at: Option<String>,
    prerelease: bool,
    draft: bool,
    body: Option<String>,
}

pub(super) struct Notes {
    pub title: SharedString,
    pub date: SharedString,
    pub points: Vec<SharedString>,
}

pub(super) fn fetch() -> Option<Vec<Notes>> {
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
    let mut releases: Vec<Release> = serde_json::from_slice(&output.stdout).ok()?;
    releases.retain(|r| !r.draft && !r.prerelease && r.published_at.is_some());
    releases.sort_by(|a, b| b.published_at.cmp(&a.published_at));
    Some(
        releases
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
            .collect(),
    )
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
