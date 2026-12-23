use std::time::Duration;
#[cfg(feature = "diagnostics")]
use std::time::Instant;

use gpui_kit::component::input::{EditorState, RopeExt as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Task, Window, div, px,
};
use markdown_preview::MarkdownPreview;

use crate::LayoutMode;

const SCROLL_SAMPLE_INTERVAL: Duration = Duration::from_millis(100);
#[cfg(feature = "diagnostics")]
const FPS_SAMPLE_INTERVAL: Duration = Duration::from_millis(500);
const PROGRESS_SLOT_MIN_WIDTH_REMS: f32 = 5.75;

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
    last_editor_revision: u64,
    last_editor_bounds: gpui_kit::Bounds<gpui_kit::Pixels>,
    viewed_percent: u8,
    fps: Option<u64>,
    #[cfg(feature = "diagnostics")]
    last_frame_count: u64,
    #[cfg(feature = "diagnostics")]
    last_frame_sample: Instant,
    _sample_task: Task<()>,
}

impl ScrollMetrics {
    pub(crate) fn new(
        editor: Entity<EditorState>,
        preview: Entity<MarkdownPreview>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let task = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(SCROLL_SAMPLE_INTERVAL).await;
                if this
                    .update_in(cx, |this, window, cx| this.sample(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            editor,
            preview,
            layout: LayoutMode::default(),
            preview_active: false,
            offsets: PaneScrollOffsets::default(),
            last_editor_revision: u64::MAX,
            last_editor_bounds: gpui_kit::Bounds::default(),
            viewed_percent: 100,
            fps: None,
            #[cfg(feature = "diagnostics")]
            last_frame_count: presented_frames(window),
            #[cfg(feature = "diagnostics")]
            last_frame_sample: Instant::now(),
            _sample_task: task,
        }
    }

    pub(crate) fn set_panes(
        &mut self,
        editor: Entity<EditorState>,
        preview: Entity<MarkdownPreview>,
        cx: &mut Context<Self>,
    ) {
        self.editor = editor;
        self.preview = preview;
        self.offsets = PaneScrollOffsets::default();
        self.last_editor_revision = u64::MAX;
        self.last_editor_bounds = gpui_kit::Bounds::default();
        self.preview_active = self.layout == LayoutMode::Preview;
        self.update_viewed_percent(cx);
        cx.notify();
    }

    pub(crate) fn set_layout(&mut self, layout: LayoutMode, cx: &mut Context<Self>) {
        self.layout = layout;
        self.preview_active = layout == LayoutMode::Preview;
        self.update_viewed_percent(cx);
        cx.notify();
    }

    fn sample(&mut self, _window: &Window, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        let editor_revision = editor.document_revision();
        let editor_bounds = editor.input_bounds();
        let offsets = PaneScrollOffsets {
            editor: f32::from((-editor.scroll_offset().y).max(px(0.))),
            preview: f32::from(self.preview.read(cx).scroll_offset()),
        };
        let previous = (self.preview_active, self.viewed_percent, self.fps);
        self.preview_active = match self.layout {
            LayoutMode::Editor => false,
            LayoutMode::Preview => true,
            LayoutMode::Split if offsets.editor != self.offsets.editor => false,
            LayoutMode::Split if offsets.preview != self.offsets.preview => true,
            LayoutMode::Split => self.preview_active,
        };
        let changed = offsets != self.offsets
            || editor_revision != self.last_editor_revision
            || editor_bounds != self.last_editor_bounds
            || self.preview_active != previous.0;
        self.offsets = offsets;
        self.last_editor_revision = editor_revision;
        self.last_editor_bounds = editor_bounds;
        if changed {
            self.update_viewed_percent(cx);
        }

        #[cfg(feature = "diagnostics")]
        {
            let now = Instant::now();
            let elapsed = now.duration_since(self.last_frame_sample);
            if elapsed >= FPS_SAMPLE_INTERVAL {
                let count = presented_frames(_window);
                self.fps = Some(
                    (count.saturating_sub(self.last_frame_count) as f64 / elapsed.as_secs_f64())
                        .round() as u64,
                );
                self.last_frame_count = count;
                self.last_frame_sample = now;
            }
        }
        if previous != (self.preview_active, self.viewed_percent, self.fps) {
            cx.notify();
        }
    }

    fn update_viewed_percent(&mut self, cx: &Context<Self>) {
        let fraction = if self.preview_active {
            self.preview.read(cx).viewed_fraction()
        } else {
            editor_viewed_fraction(self.editor.read(cx))
        };
        self.viewed_percent = (fraction.clamp(0., 1.) * 100.).floor() as u8;
    }
}

impl Render for ScrollMetrics {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "diagnostics")]
        let fps = self
            .fps
            .map_or_else(|| "— FPS".to_string(), |fps| format!("{fps} FPS"));
        let percent = self.viewed_percent;
        let progress = div()
            .id("viewed-percent")
            .tooltip(move |window, cx| {
                Tooltip::new(format!("Scrolled through {percent}% of the note")).build(window, cx)
            })
            .min_w(gpui_kit::rems(PROGRESS_SLOT_MIN_WIDTH_REMS))
            .flex()
            .justify_end()
            .child(format!("{percent}% scrolled"));
        let metrics = div().flex().items_center().gap_4();
        #[cfg(feature = "diagnostics")]
        let metrics = metrics.child(div().min_w_16().child(fps));
        metrics.child(progress)
    }
}

fn editor_viewed_fraction(editor: &EditorState) -> f32 {
    let text = editor.text();
    if text.len() == 0 {
        return 1.;
    }
    let Some(text_bounds) = editor.text_bounds() else {
        return 0.;
    };
    let viewport_bottom = editor.input_bounds().bottom() - text_bounds.top();
    let mut last_visible = None;
    for (row, top, bottom) in editor.laid_out_row_bounds() {
        let height = bottom - top;
        if top < viewport_bottom && height > px(0.) {
            last_visible = Some((row, top, height));
        }
    }
    let Some((row, top, height)) = last_visible else {
        return 0.;
    };
    let start = text.line_start_offset(row);
    let end = text.line_end_offset(row);
    let fraction = ((viewport_bottom - top) / height).clamp(0., 1.);
    let viewed = start as f32 + (end - start) as f32 * fraction;
    (viewed / text.len() as f32).clamp(0., 1.)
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
