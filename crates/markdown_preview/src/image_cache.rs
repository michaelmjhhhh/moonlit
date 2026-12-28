use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use foldhash::HashMap;
use futures::{StreamExt as _, channel::mpsc};
use gpui_kit::{
    App, AppContext as _, Entity, EntityId, ImageCache, ImageCacheError, ImageCacheItem,
    RenderImage, Resource, Task, WeakEntity, Window,
};
use notify::Watcher as _;

use crate::image_decode;
use gpui_kit::component::ActiveTheme as _;

const DECODED_BYTE_BUDGET: usize = 64 * 1024 * 1024;
const ENTRY_BUDGET: usize = 128;
const MAX_DECODED_WIDTH: u32 = 2048;

type LoadResult = Result<Arc<RenderImage>, ImageCacheError>;

enum State {
    Decoding(HashSet<EntityId>),
    Loading(ImageCacheItem),
    Fitting(HashSet<EntityId>),
    Loaded(LoadResult),
}

struct Entry {
    drawing_path: Option<PathBuf>,
    state: State,
    task: Option<Task<()>>,
    last_used: u64,
    bytes: usize,
}

impl Entry {
    fn image(&self) -> Option<Arc<RenderImage>> {
        match &self.state {
            State::Decoding(_) | State::Fitting(_) => None,
            State::Loading(item) => item.get().and_then(Result::ok),
            State::Loaded(result) => result.clone().ok(),
        }
    }
}

#[derive(Default)]
struct DrawingChanges {
    paths: HashSet<PathBuf>,
    rescan: bool,
}

struct DrawingWatcher {
    watcher: notify::RecommendedWatcher,
    folders: HashSet<PathBuf>,
    views: HashSet<EntityId>,
    _task: Task<()>,
}

pub struct PreviewImageCache {
    drawings: Option<DrawingWatcher>,
    this: WeakEntity<Self>,
    entries: HashMap<Resource, Entry>,
    total_bytes: usize,
    loading_count: usize,
    frame: u64,
    dark: bool,
}

impl PreviewImageCache {
    pub fn new(cx: &mut App) -> Entity<Self> {
        let cache = cx.new(|cx| Self {
            this: cx.weak_entity(),
            drawings: None,
            entries: HashMap::default(),
            total_bytes: 0,
            loading_count: 0,
            frame: 0,
            dark: cx.theme().is_dark(),
        });
        cx.observe_release(&cache, |cache, cx| cache.clear(cx))
            .detach();
        cache
    }

    pub(crate) fn clear(&mut self, cx: &mut App) {
        self.drawings = None;
        self.total_bytes = 0;
        self.loading_count = 0;
        let images = std::mem::take(&mut self.entries)
            .into_values()
            .filter_map(|entry| entry.image())
            .collect::<Vec<_>>();
        // EXTERNAL(gpui): `drop_image` may run while a window is borrowed; defer so every window frees GPU tiles.
        if !images.is_empty() {
            cx.defer(move |cx| {
                for image in images {
                    cx.drop_image(image, None);
                }
            });
        }
    }

    fn watch_drawing(&mut self, path: &std::path::Path, view: EntityId, cx: &mut App) {
        let Some(folder) = path.parent() else { return };
        if cx.is_test() {
            return;
        }
        if self.drawings.is_none() {
            let (mut sender, mut events) = mpsc::channel(1);
            let changes = Arc::new(Mutex::new(DrawingChanges::default()));
            let pending = changes.clone();
            let Ok(watcher) =
                notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                    if let Ok(event) = event
                        && !event.kind.is_access()
                        && (event.need_rescan() || event.paths.iter().any(|p| board::is_board(p)))
                    {
                        let mut batch = pending.lock().unwrap();
                        if event.need_rescan() || batch.paths.len() >= ENTRY_BUDGET {
                            batch.rescan = true;
                        } else if !batch.rescan {
                            batch.paths.extend(event.paths);
                        }
                        sender.try_send(()).ok();
                    }
                })
            else {
                return;
            };
            let this = self.this.clone();
            let task = cx.spawn(async move |cx| {
                while events.next().await.is_some() {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(100))
                        .await;
                    while events.try_recv().is_ok() {}
                    let DrawingChanges { paths, rescan } =
                        std::mem::take(&mut *changes.lock().unwrap());
                    if this
                        .update(cx, |cache, cx| {
                            if cache.invalidate_drawings(|path| rescan || paths.contains(path), cx)
                                && let Some(drawings) = &cache.drawings
                            {
                                let cx: &mut App = cx;
                                for view in &drawings.views {
                                    cx.notify(*view);
                                }
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            });
            self.drawings = Some(DrawingWatcher {
                watcher,
                folders: HashSet::new(),
                views: HashSet::new(),
                _task: task,
            });
        }
        let Some(drawings) = &mut self.drawings else {
            return;
        };
        drawings.views.insert(view);
        // EXTERNAL(posix): Atomic saves replace the file, so watch its parent directory.
        if !drawings.folders.contains(folder)
            && drawings
                .watcher
                .watch(folder, notify::RecursiveMode::NonRecursive)
                .is_ok()
        {
            drawings.folders.insert(folder.to_owned());
        }
    }

    pub(crate) fn invalidate_drawings(
        &mut self,
        changed: impl Fn(&Path) -> bool,
        cx: &mut App,
    ) -> bool {
        let count = self.entries.len();
        self.entries.retain(|resource, entry| {
            let Some(path) = entry.drawing_path.as_deref() else {
                return true;
            };
            if !changed(path) && !matches!(resource, Resource::Path(original) if changed(original))
            {
                return true;
            }
            self.total_bytes = self.total_bytes.saturating_sub(entry.bytes);
            if matches!(entry.state, State::Loading(_)) {
                self.loading_count = self.loading_count.saturating_sub(1);
            }
            if let Some(image) = entry.image() {
                cx.defer(move |cx| cx.drop_image(image, None));
            }
            false
        });
        count != self.entries.len()
    }

    pub(crate) fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
    }

    pub(crate) fn finish_frame(&mut self, window: &mut Window, cx: &mut App) {
        if self.loading_count > 0 {
            for entry in self.entries.values_mut() {
                if let State::Loading(item) = &entry.state
                    && let Some(result) = item.get()
                {
                    let new_bytes = result.as_ref().map_or(0, |image| decoded_bytes(image));
                    if new_bytes != entry.bytes {
                        self.total_bytes = self
                            .total_bytes
                            .saturating_sub(entry.bytes)
                            .saturating_add(new_bytes);
                        entry.bytes = new_bytes;
                    }
                }
            }
        }
        if self.total_bytes <= DECODED_BYTE_BUDGET && self.entries.len() <= ENTRY_BUDGET {
            return;
        }
        let mut evictable = Vec::new();
        for (source, entry) in &self.entries {
            if entry.last_used != self.frame {
                evictable.push((entry.last_used, source.clone()));
            }
        }
        evictable.sort_unstable_by_key(|(last_used, _)| *last_used);
        for (_, source) in evictable {
            if self.total_bytes <= DECODED_BYTE_BUDGET && self.entries.len() <= ENTRY_BUDGET {
                break;
            }
            if let Some(entry) = self.entries.remove(&source) {
                if matches!(entry.state, State::Loading(_)) {
                    self.loading_count = self.loading_count.saturating_sub(1);
                }
                self.total_bytes = self.total_bytes.saturating_sub(entry.bytes);
                if let Some(image) = entry.image() {
                    cx.drop_image(image, Some(window));
                }
            }
        }
        if let Some(drawings) = &mut self.drawings {
            let folders: HashSet<_> = self
                .entries
                .keys()
                .filter_map(|source| match source {
                    Resource::Path(path) if board::is_board(path) => path.parent(),
                    _ => None,
                })
                .collect();
            drawings.folders.retain(|folder| {
                if folders.contains(folder.as_path()) {
                    return true;
                }
                drawings.watcher.unwatch(folder).ok();
                false
            });
        }
    }

    fn decode_local(&self, resource: Resource, path: PathBuf, cx: &mut App) -> Task<()> {
        let this = self.this.clone();
        let dark = self.dark;
        cx.spawn(async move |cx| {
            let decoded = cx
                .background_spawn(async move {
                    if board::is_board(&path) {
                        image_decode::drawing(&path, MAX_DECODED_WIDTH, dark)
                    } else {
                        image_decode::decode_fitted(&path, MAX_DECODED_WIDTH)
                    }
                })
                .await;
            this.update(cx, |cache, cx| {
                if !cache.entries.contains_key(&resource) {
                    return;
                }
                let (next_state, new_bytes, became_loading) = match decoded {
                    Some(image) => {
                        let bytes = decoded_bytes(&image);
                        (State::Loaded(Ok(image)), bytes, false)
                    }
                    None => (State::Loading(ImageCacheItem::new(&resource, cx)), 0, true),
                };
                let Some(entry) = cache.entries.get_mut(&resource) else {
                    return;
                };
                if became_loading {
                    cache.loading_count += 1;
                }
                cache.total_bytes = cache
                    .total_bytes
                    .saturating_sub(entry.bytes)
                    .saturating_add(new_bytes);
                entry.bytes = new_bytes;
                entry.task = None;
                let previous = std::mem::replace(&mut entry.state, next_state);
                if let State::Decoding(views) = previous {
                    let cx: &mut App = cx;
                    for view in views {
                        cx.notify(view);
                    }
                }
            })
            .ok();
        })
    }

    fn fit(&self, resource: Resource, image: Arc<RenderImage>, cx: &mut App) -> Task<()> {
        let this = self.this.clone();
        cx.spawn(async move |cx| {
            let fitted = cx
                .background_spawn(async move { fit_width(&image).unwrap_or(image) })
                .await;
            this.update(cx, |cache, cx| {
                let Some(entry) = cache.entries.get_mut(&resource) else {
                    return;
                };
                let new_bytes = decoded_bytes(&fitted);
                cache.total_bytes = cache
                    .total_bytes
                    .saturating_sub(entry.bytes)
                    .saturating_add(new_bytes);
                entry.bytes = new_bytes;
                entry.task = None;
                let previous = std::mem::replace(&mut entry.state, State::Loaded(Ok(fitted)));
                if let State::Fitting(views) = previous {
                    let cx: &mut App = cx;
                    for view in views {
                        cx.notify(view);
                    }
                }
            })
            .ok();
        })
    }
}

impl ImageCache for PreviewImageCache {
    fn load(
        &mut self,
        resource: &Resource,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<LoadResult> {
        if self.dark != cx.theme().is_dark() {
            self.dark = cx.theme().is_dark();
            self.invalidate_drawings(|_| true, cx);
        }
        let frame = self.frame;
        if !self.entries.contains_key(resource) {
            if let Resource::Path(path) = resource {
                let drawing_path = board::is_board(path).then(|| {
                    self.watch_drawing(path, window.current_view(), cx);
                    path.canonicalize()
                        .ok()
                        .or_else(|| {
                            Some(path.parent()?.canonicalize().ok()?.join(path.file_name()?))
                        })
                        .unwrap_or_else(|| path.to_path_buf())
                });
                let task = self.decode_local(resource.clone(), path.to_path_buf(), cx);
                self.entries.insert(
                    resource.clone(),
                    Entry {
                        drawing_path,
                        state: State::Decoding(HashSet::from([window.current_view()])),
                        task: Some(task),
                        last_used: frame,
                        bytes: 0,
                    },
                );
                return None;
            }
            self.loading_count += 1;
            self.entries.insert(
                resource.clone(),
                Entry {
                    drawing_path: None,
                    state: State::Loading(ImageCacheItem::new(resource, cx)),
                    task: None,
                    last_used: frame,
                    bytes: 0,
                },
            );
        }
        let entry = self.entries.get_mut(resource)?;
        entry.last_used = frame;
        let image = match &mut entry.state {
            State::Loaded(result) => return Some(result.clone()),
            State::Decoding(views) | State::Fitting(views) => {
                views.insert(window.current_view());
                return None;
            }
            State::Loading(item) => match item.use_image(window)? {
                Ok(image) if needs_fit(&image) => image,
                result => {
                    self.loading_count = self.loading_count.saturating_sub(1);
                    let new_bytes = result.as_ref().map_or(0, |image| decoded_bytes(image));
                    self.total_bytes = self
                        .total_bytes
                        .saturating_sub(entry.bytes)
                        .saturating_add(new_bytes);
                    entry.bytes = new_bytes;
                    entry.state = State::Loaded(result.clone());
                    return Some(result);
                }
            },
        };
        self.loading_count = self.loading_count.saturating_sub(1);
        self.total_bytes = self.total_bytes.saturating_sub(entry.bytes);
        entry.bytes = 0;
        entry.state = State::Fitting(HashSet::from([window.current_view()]));
        let task = self.fit(resource.clone(), image, cx);
        if let Some(entry) = self.entries.get_mut(resource) {
            entry.task = Some(task);
        }
        None
    }
}

fn needs_fit(image: &RenderImage) -> bool {
    image.frame_count() == 1 && u32::from(image.size(0).width) > MAX_DECODED_WIDTH
}

fn fit_width(image: &RenderImage) -> Option<Arc<RenderImage>> {
    let size = image.size(0);
    let (width, height) = (u32::from(size.width), u32::from(size.height));
    let pixels =
        image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(width, height, image.as_bytes(0)?)?;
    let fitted_height = (u64::from(height) * u64::from(MAX_DECODED_WIDTH) / u64::from(width))
        .clamp(1, u64::from(u32::MAX)) as u32;
    // EXTERNAL(image): `imageops::thumbnail` averages all four channels identically without float buffers, preserving GPUI's BGRA bytes.
    let fitted = image::imageops::thumbnail(&pixels, MAX_DECODED_WIDTH, fitted_height);
    let frame = image::Frame::from_parts(fitted, 0, 0, image.delay(0));
    Some(Arc::new(RenderImage::new([frame])))
}

fn decoded_bytes(image: &RenderImage) -> usize {
    (0..image.frame_count()).fold(0usize, |bytes, frame| {
        bytes.saturating_add(image.as_bytes(frame).map_or(0, <[u8]>::len))
    })
}
