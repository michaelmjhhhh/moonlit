use std::sync::{
    Mutex,
    atomic::{AtomicU8, AtomicUsize, Ordering},
};

use block2::RcBlock;
use futures::{StreamExt, channel::mpsc};
use gpui::{ForegroundExecutor, Task, ThermalState};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSObjectProtocol, NSProcessInfo,
    NSProcessInfoThermalState, NSProcessInfoThermalStateDidChangeNotification,
};

const THERMAL_NOMINAL: u8 = 0;
const THERMAL_FAIR: u8 = 1;
const THERMAL_SERIOUS: u8 = 2;
const THERMAL_CRITICAL: u8 = 3;

static CACHED_THERMAL_STATE: AtomicU8 = AtomicU8::new(THERMAL_NOMINAL);
static ACTIVE_DEFAULT_OBSERVERS: AtomicUsize = AtomicUsize::new(0);
static THERMAL_REFRESH_LOCK: Mutex<()> = Mutex::new(());

fn encode_thermal_state(state: ThermalState) -> u8 {
    match state {
        ThermalState::Nominal => THERMAL_NOMINAL,
        ThermalState::Fair => THERMAL_FAIR,
        ThermalState::Serious => THERMAL_SERIOUS,
        ThermalState::Critical => THERMAL_CRITICAL,
    }
}

fn decode_thermal_state(raw: u8) -> ThermalState {
    match raw {
        THERMAL_FAIR => ThermalState::Fair,
        THERMAL_SERIOUS => ThermalState::Serious,
        THERMAL_CRITICAL => ThermalState::Critical,
        _ => ThermalState::Nominal,
    }
}

fn read_process_thermal_state() -> ThermalState {
    match NSProcessInfo::processInfo().thermalState() {
        NSProcessInfoThermalState::Fair => ThermalState::Fair,
        NSProcessInfoThermalState::Serious => ThermalState::Serious,
        NSProcessInfoThermalState::Critical => ThermalState::Critical,
        _ => ThermalState::Nominal,
    }
}

fn refresh_cached_thermal_state() {
    let _guard = THERMAL_REFRESH_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    CACHED_THERMAL_STATE.store(
        encode_thermal_state(read_process_thermal_state()),
        Ordering::Release,
    );
}

pub fn thermal_state() -> ThermalState {
    if ACTIVE_DEFAULT_OBSERVERS.load(Ordering::Acquire) > 0 {
        decode_thermal_state(CACHED_THERMAL_STATE.load(Ordering::Acquire))
    } else {
        read_process_thermal_state()
    }
}

pub struct ThermalObserver {
    center: Retained<NSNotificationCenter>,
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
    tracks_default_cache: bool,
    _task: Task<()>,
}

impl ThermalObserver {
    pub fn new(executor: &ForegroundExecutor, callback: Box<dyn FnMut()>) -> Self {
        let observer = Self::with_center_tracked(
            NSNotificationCenter::defaultCenter(),
            executor,
            callback,
            true,
        );
        // Sample after installing the observer so no transition can slip into the gap.
        refresh_cached_thermal_state();
        ACTIVE_DEFAULT_OBSERVERS.fetch_add(1, Ordering::Release);
        observer
    }

    #[cfg(test)]
    fn with_center(
        center: Retained<NSNotificationCenter>,
        executor: &ForegroundExecutor,
        callback: Box<dyn FnMut()>,
    ) -> Self {
        Self::with_center_tracked(center, executor, callback, false)
    }

    fn with_center_tracked(
        center: Retained<NSNotificationCenter>,
        executor: &ForegroundExecutor,
        mut callback: Box<dyn FnMut()>,
        tracks_default_cache: bool,
    ) -> Self {
        let (sender, mut receiver) = mpsc::unbounded();
        let block = RcBlock::new(move |_: std::ptr::NonNull<NSNotification>| {
            if tracks_default_cache {
                refresh_cached_thermal_state();
            }
            // NotificationCenter can call synchronously or off-thread. Never enter
            // application code here: GPUI may already be borrowed on the main thread.
            if sender.unbounded_send(()).is_err() {
                log::debug!("thermal observer stopped before notification delivery");
            }
        });
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSProcessInfoThermalStateDidChangeNotification),
                Some(&NSProcessInfo::processInfo()),
                None,
                &block,
            )
        };
        let task = executor.spawn(async move {
            while receiver.next().await.is_some() {
                callback();
            }
        });
        Self {
            center,
            observer,
            tracks_default_cache,
            _task: task,
        }
    }
}

impl Drop for ThermalObserver {
    fn drop(&mut self) {
        if self.tracks_default_cache {
            ACTIVE_DEFAULT_OBSERVERS.fetch_sub(1, Ordering::AcqRel);
        }
        unsafe {
            self.center.removeObserver(self.observer.as_ref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    // Tests run concurrently in one process, so they cannot share the default center.
    fn post_thermal_notification(center: &NSNotificationCenter) {
        unsafe {
            center.postNotificationName_object(
                NSProcessInfoThermalStateDidChangeNotification,
                Some(&NSProcessInfo::processInfo()),
            );
        }
    }

    #[gpui::test]
    fn notifications_are_deferred_and_cancelled_on_drop(cx: &mut gpui::TestAppContext) {
        let center = NSNotificationCenter::new();
        let calls = Rc::new(Cell::new(0));
        let observer = ThermalObserver::with_center(
            center.clone(),
            &cx.foreground_executor,
            Box::new({
                let calls = calls.clone();
                move || calls.set(calls.get() + 1)
            }),
        );
        let post_notification = || post_thermal_notification(&center);
        post_notification();
        assert_eq!(calls.get(), 0);
        cx.run_until_parked();
        assert_eq!(calls.get(), 1);

        post_notification();
        drop(observer);
        cx.run_until_parked();
        assert_eq!(calls.get(), 1);
        post_notification();
        cx.run_until_parked();
        assert_eq!(calls.get(), 1);
    }
}
