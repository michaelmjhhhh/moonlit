#[cfg(feature = "diagnostics")]
use std::time::{Duration, Instant};

#[cfg(feature = "diagnostics")]
use gpui_kit::Task;
use gpui_kit::component::input::{EditorState, RopeExt as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};
use markdown_preview::{MarkdownPreview, MarkdownPreviewEvent};

use crate::LayoutMode;
use crate::editor_pane::{EditorLayoutChanged, EditorPane};

#[cfg(feature = "diagnostics")]
const FPS_SAMPLE_INTERVAL: Duration = Duration::from_millis(500);
const PROGRESS_SLOT_MIN_WIDTH_REMS: f32 = 2.5;

#[derive(Clone, Copy, Default, PartialEq)]
struct PaneScrollOffsets {
    editor: f32,
    preview: f32,
}

// EXTERNAL(gpui): separate view entity so periodic notify() does not invalidate the editor view.
pub(crate) struct ScrollMetrics {
    editor: Entity<EditorState>,
    preview: Entity<MarkdownPreview>,
    layout: LayoutMode,
    preview_active: bool,
    offsets: PaneScrollOffsets,
    viewed_percent: u8,
    scrollable: bool,
    #[cfg(feature = "diagnostics")]
    fps: Option<u64>,
    #[cfg(feature = "diagnostics")]
    last_frame_count: u64,
    #[cfg(feature = "diagnostics")]
    last_frame_sample: Instant,
    #[cfg(feature = "diagnostics")]
    _fps_task: Task<()>,
    _window_bounds: Subscription,
    pane_subscriptions: [Subscription; 2],
}

impl ScrollMetrics {
    pub(crate) fn new(
        editor: Entity<EditorState>,
        editor_pane: Entity<EditorPane>,
        preview: Entity<MarkdownPreview>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        #[cfg(feature = "diagnostics")]
        let fps_task = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(FPS_SAMPLE_INTERVAL).await;
                if this
                    .update_in(cx, |this, window, cx| this.sample_fps(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        let window_bounds = cx.observe_window_bounds(window, |this, _, cx| this.sample(cx));
        let pane_subscriptions = Self::subscribe_panes(&editor_pane, &preview, cx);
        Self {
            editor,
            preview,
            layout: LayoutMode::default(),
            preview_active: false,
            offsets: PaneScrollOffsets::default(),
            viewed_percent: 100,
            scrollable: false,
            #[cfg(feature = "diagnostics")]
            fps: None,
            #[cfg(feature = "diagnostics")]
            last_frame_count: presented_frames(window),
            #[cfg(feature = "diagnostics")]
            last_frame_sample: Instant::now(),
            #[cfg(feature = "diagnostics")]
            _fps_task: fps_task,
            _window_bounds: window_bounds,
            pane_subscriptions,
        }
    }

    fn subscribe_panes(
        editor_pane: &Entity<EditorPane>,
        preview: &Entity<MarkdownPreview>,
        cx: &mut Context<Self>,
    ) -> [Subscription; 2] {
        [
            cx.subscribe(editor_pane, |this, _, _: &EditorLayoutChanged, cx| {
                this.sample(cx)
            }),
            cx.subscribe(
                preview,
                |this, _, event: &MarkdownPreviewEvent, cx| match event {
                    MarkdownPreviewEvent::Scrolled | MarkdownPreviewEvent::DocumentChanged => {
                        this.sample(cx)
                    }
                    MarkdownPreviewEvent::ToggleTask { .. } => {}
                },
            ),
        ]
    }

    fn current_offsets(&self, cx: &Context<Self>) -> PaneScrollOffsets {
        PaneScrollOffsets {
            editor: f32::from((-self.editor.read(cx).scroll_offset().y).max(px(0.))),
            preview: f32::from(self.preview.read(cx).scroll_offset()),
        }
    }

    pub(crate) fn set_panes(
        &mut self,
        editor: Entity<EditorState>,
        editor_pane: Entity<EditorPane>,
        preview: Entity<MarkdownPreview>,
        cx: &mut Context<Self>,
    ) {
        self.pane_subscriptions = Self::subscribe_panes(&editor_pane, &preview, cx);
        self.editor = editor;
        self.preview = preview;
        self.offsets = self.current_offsets(cx);
        self.preview_active = self.layout == LayoutMode::Preview;
        self.update_viewed_percent(cx);
        cx.notify();
    }

    pub(crate) fn set_layout(&mut self, layout: LayoutMode, cx: &mut Context<Self>) {
        self.layout = layout;
        self.offsets = self.current_offsets(cx);
        self.preview_active = layout == LayoutMode::Preview;
        self.update_viewed_percent(cx);
        cx.notify();
    }

    fn sample(&mut self, cx: &mut Context<Self>) {
        let offsets = self.current_offsets(cx);
        let previous = (self.preview_active, self.viewed_percent, self.scrollable);
        self.preview_active = match self.layout {
            LayoutMode::Editor => false,
            LayoutMode::Preview => true,
            LayoutMode::Split if offsets.editor != self.offsets.editor => false,
            LayoutMode::Split if offsets.preview != self.offsets.preview => true,
            LayoutMode::Split => self.preview_active,
        };
        self.offsets = offsets;
        self.update_viewed_percent(cx);

        if previous != (self.preview_active, self.viewed_percent, self.scrollable) {
            cx.notify();
        }
    }

    #[cfg(feature = "diagnostics")]
    fn sample_fps(&mut self, window: &Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_frame_sample);
        if elapsed < FPS_SAMPLE_INTERVAL {
            return;
        }
        let count = presented_frames(window);
        let next = Some(
            (count.saturating_sub(self.last_frame_count) as f64 / elapsed.as_secs_f64()).round()
                as u64,
        );
        self.last_frame_count = count;
        self.last_frame_sample = now;
        if self.fps != next {
            self.fps = next;
            cx.notify();
        }
    }

    fn update_viewed_percent(&mut self, cx: &Context<Self>) {
        let (fraction, offset) = if self.preview_active {
            (
                self.preview.read(cx).viewed_fraction(),
                self.offsets.preview,
            )
        } else {
            (
                editor_viewed_fraction(self.editor.read(cx)),
                self.offsets.editor,
            )
        };
        match fraction {
            Some(fraction) => {
                self.viewed_percent = (fraction.clamp(0., 1.) * 100.).floor() as u8;
                self.scrollable = offset > 0.5 || self.viewed_percent < 100;
            }
            None => {
                self.scrollable = false;
            }
        }
    }
}

impl Render for ScrollMetrics {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "diagnostics")]
        let fps = self
            .fps
            .map_or_else(|| "— FPS".to_string(), |fps| format!("{fps} FPS"));
        let percent = self.viewed_percent;
        let progress = self.scrollable.then(|| {
            div()
                .id("viewed-percent")
                .tooltip(move |window, cx| {
                    Tooltip::new(format!("Scrolled through {percent}% of the note"))
                        .build(window, cx)
                })
                .min_w(gpui_kit::rems(PROGRESS_SLOT_MIN_WIDTH_REMS))
                .flex()
                .justify_end()
                .child(format!("{percent}%"))
        });
        let has_content = cfg!(feature = "diagnostics") || progress.is_some();
        let metrics = div()
            .flex()
            .items_center()
            .gap_4()
            .when(has_content, |this| this.ml_4());
        #[cfg(feature = "diagnostics")]
        let metrics = metrics.child(div().min_w_16().child(fps));
        metrics.children(progress)
    }
}

fn editor_viewed_fraction(editor: &EditorState) -> Option<f32> {
    let text = editor.text();
    if text.len() == 0 {
        return Some(1.);
    }
    let text_bounds = editor.text_bounds()?;
    let viewport_bottom = editor.input_bounds().bottom() - text_bounds.top();
    let mut last_visible = None;
    for (row, top, bottom) in editor.laid_out_row_bounds() {
        let height = bottom - top;
        if top < viewport_bottom && height > px(0.) {
            last_visible = Some((row, top, height));
        }
    }
    let (row, top, height) = last_visible?;
    let start = text.line_start_offset(row);
    let end = text.line_end_offset(row);
    let fraction = ((viewport_bottom - top) / height).clamp(0., 1.);
    let viewed = start as f32 + (end - start) as f32 * fraction;
    Some((viewed / text.len() as f32).clamp(0., 1.))
}

// EXTERNAL(gpui): Window::frame_duration_snapshot reports presented frames without enabling trace collection.
#[cfg(feature = "diagnostics")]
fn presented_frames(window: &Window) -> u64 {
    window
        .frame_duration_snapshot()
        .by_refresh_interval
        .iter()
        .map(|frames| frames.frames_on_time + frames.frames_late + frames.frames_unmeasured)
        .sum()
}
