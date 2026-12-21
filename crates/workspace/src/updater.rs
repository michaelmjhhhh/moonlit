use chrono::{DateTime, Datelike as _, Local};
use gpui_kit::{App, Global};

pub const RELEASES_URL: &str = "https://github.com/michaelmjhhhh/moonlit/releases";

gpui_kit::actions!(moonlit, [CheckForUpdates]);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UpdaterStatus {
    automatically_checks: bool,
    automatically_downloads: bool,
    last_checked_unix_secs: Option<i64>,
    can_check: bool,
}

impl UpdaterStatus {
    pub fn new(
        automatically_checks: bool,
        automatically_downloads: bool,
        last_checked_unix_secs: Option<i64>,
        can_check: bool,
    ) -> Self {
        Self {
            automatically_checks,
            automatically_downloads,
            last_checked_unix_secs,
            can_check,
        }
    }

    pub fn automatically_checks(&self) -> bool {
        self.automatically_checks
    }

    pub fn automatically_downloads(&self) -> bool {
        self.automatically_downloads
    }

    pub fn last_checked_unix_secs(&self) -> Option<i64> {
        self.last_checked_unix_secs
    }

    pub fn can_check(&self) -> bool {
        self.can_check
    }
}

pub trait UpdaterBackend: 'static {
    fn status(&mut self) -> Option<UpdaterStatus>;
    fn check_for_updates(&mut self) -> bool;
    fn set_automatically_checks(&mut self, enabled: bool);
    fn set_automatically_downloads(&mut self, enabled: bool);
}

struct RegisteredUpdater(Box<dyn UpdaterBackend>);

impl Global for RegisteredUpdater {}

pub fn register_updater(backend: impl UpdaterBackend, cx: &mut App) {
    cx.set_global(RegisteredUpdater(Box::new(backend)));
}

pub(crate) fn is_registered(cx: &App) -> bool {
    cx.has_global::<RegisteredUpdater>()
}

pub fn status(cx: &mut App) -> Option<UpdaterStatus> {
    if !cx.has_global::<RegisteredUpdater>() {
        return None;
    }
    cx.global_mut::<RegisteredUpdater>().0.status()
}

pub fn check_for_updates(cx: &mut App) -> bool {
    if !cx.has_global::<RegisteredUpdater>() {
        return false;
    }
    cx.global_mut::<RegisteredUpdater>().0.check_for_updates()
}

pub fn set_automatically_checks(enabled: bool, cx: &mut App) {
    if !cx.has_global::<RegisteredUpdater>() {
        return;
    }
    cx.global_mut::<RegisteredUpdater>()
        .0
        .set_automatically_checks(enabled);
}

pub fn set_automatically_downloads(enabled: bool, cx: &mut App) {
    if !cx.has_global::<RegisteredUpdater>() {
        return;
    }
    cx.global_mut::<RegisteredUpdater>()
        .0
        .set_automatically_downloads(enabled);
}

pub(crate) fn format_last_checked(last_checked_unix_secs: Option<i64>) -> String {
    format_last_checked_at(last_checked_unix_secs, Local::now())
}

fn format_last_checked_at(last_checked_unix_secs: Option<i64>, now: DateTime<Local>) -> String {
    let Some(secs) = last_checked_unix_secs else {
        return "Not checked yet".into();
    };
    let Some(utc) = DateTime::from_timestamp(secs, 0) else {
        return "Not checked yet".into();
    };
    let checked = utc.with_timezone(&Local);
    let elapsed = now.signed_duration_since(checked).num_seconds();
    if elapsed < 60 {
        return "Last checked just now".into();
    }
    let today = now.date_naive();
    let checked_date = checked.date_naive();
    if checked_date == today {
        return format!("Last checked today at {}", checked.format("%H:%M"));
    }
    if today.pred_opt() == Some(checked_date) {
        return format!("Last checked yesterday at {}", checked.format("%H:%M"));
    }
    if checked.year() == now.year() {
        return format!("Last checked {}", checked.format("%b %-d"));
    }
    format!("Last checked {}", checked.format("%b %-d, %Y"))
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone as _;

    use super::*;

    fn local(year: i32, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(year, month, day, hour, min, sec)
            .single()
            .unwrap()
    }

    #[test]
    fn formats_last_checked_dates() {
        let now = local(2026, 12, 21, 16, 30, 0);
        assert_eq!(format_last_checked_at(None, now), "Not checked yet");
        assert_eq!(
            format_last_checked_at(Some(local(2026, 12, 21, 16, 29, 30).timestamp()), now),
            "Last checked just now"
        );
        assert_eq!(
            format_last_checked_at(Some(local(2026, 12, 21, 9, 5, 0).timestamp()), now),
            "Last checked today at 09:05"
        );
        assert_eq!(
            format_last_checked_at(Some(local(2026, 12, 20, 18, 45, 0).timestamp()), now),
            "Last checked yesterday at 18:45"
        );
        assert_eq!(
            format_last_checked_at(Some(local(2026, 12, 18, 10, 0, 0).timestamp()), now),
            "Last checked Dec 18"
        );
        assert_eq!(
            format_last_checked_at(Some(local(2025, 11, 4, 10, 0, 0).timestamp()), now),
            "Last checked Nov 4, 2025"
        );
    }
}
