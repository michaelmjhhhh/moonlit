use std::path::{Path, PathBuf};

use gpui_kit::component::WindowExt as _;
use gpui_kit::{Context, Window};

use super::{NoteTarget, Workspace};

const MAX_VISITS: usize = 101;

#[derive(Default)]
pub(super) struct Navigation {
    visits: Vec<PathBuf>,
    current: usize,
    pending: Option<usize>,
}

#[derive(Clone, Copy)]
pub(super) enum Direction {
    Back,
    Forward,
}

impl Navigation {
    pub(super) fn rename(&mut self, from: &Path, to: &Path) {
        for visit in &mut self.visits {
            if let Some(path) = super::renamed_path(visit, from, to) {
                *visit = path;
            }
        }
    }

    fn visit(&mut self, path: &Path) {
        if let Some(index) = self.pending.take()
            && self.visits[index] == path
        {
            self.current = index;
            return;
        }
        if self
            .visits
            .get(self.current)
            .is_some_and(|here| here == path)
        {
            return;
        }
        self.visits.truncate(self.current + 1);
        if self.visits.len() == MAX_VISITS {
            self.visits.remove(0);
        }
        self.current = self.visits.len();
        self.visits.push(path.to_owned());
    }

    fn target(&mut self, direction: Direction, untitled: bool) -> Option<PathBuf> {
        let here = self.visits.get(self.current)?;
        let index = match direction {
            Direction::Back if untitled => self.current,
            Direction::Back => (0..self.current).rev().find(|&i| self.visits[i] != *here)?,
            Direction::Forward => {
                (self.current + 1..self.visits.len()).find(|&i| self.visits[i] != *here)?
            }
        };
        let path = self.visits.get(index)?.clone();
        self.pending = Some(index);
        Some(path)
    }

    pub(super) fn failed(&mut self, missing: bool) -> Option<Direction> {
        let index = self.pending.take()?;
        if !missing {
            return None;
        }
        self.visits.remove(index);
        if index <= self.current {
            self.current = self.current.saturating_sub(1);
            Some(Direction::Back)
        } else {
            Some(Direction::Forward)
        }
    }
}

impl Workspace {
    pub(super) fn record_visit(&mut self) {
        if let Some(path) = self.tabs[self.active_tab].document.path() {
            self.navigation.visit(path);
        }
    }

    pub(super) fn navigate(
        &mut self,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() || self.settings_open || window.has_active_dialog(cx) {
            return;
        }
        let untitled = self.tab().document.path().is_none();
        let Some(path) = self.navigation.target(direction, untitled) else {
            return;
        };
        if self.showing_diff() {
            self.close_diff(window, cx);
        }
        let target = if self.tab().document.is_dirty() {
            NoteTarget::Tab
        } else {
            NoteTarget::Current
        };
        self.open_note(path, target, window, cx);
    }
}
