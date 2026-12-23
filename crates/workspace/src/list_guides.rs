use std::cell::RefCell;
use std::ops::{Range, RangeInclusive};

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{EditorState, Rope, RopeExt as _};
use gpui_kit::{
    App, Bounds, ContentMask, Entity, EntityId, Pixels, SharedString, TextRun, Window, fill, point,
    px, size,
};

use crate::list_continuation;
use crate::typography::Typography;

const MAX_CONTEXT_ROWS: usize = 1000;
const GUIDE_VERTICAL_GAP_RATIO: f32 = 0.2;
const ACTIVE_GUIDE_OPACITY: f32 = 0.45;
const MAX_CACHED_MARKER_WIDTHS: usize = 64;

#[derive(Clone, Debug, PartialEq)]
struct ListGuide {
    item_row: usize,
    marker: Range<usize>,
    rows: RangeInclusive<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct GuidesCacheKey {
    editor_id: EntityId,
    revision: u64,
    start: usize,
    end: usize,
}

struct GuidesCache {
    key: Option<GuidesCacheKey>,
    guides: Vec<ListGuide>,
    font_family: SharedString,
    font_size_bits: u32,
    marker_widths: Vec<MarkerWidth>,
}

impl Default for GuidesCache {
    fn default() -> Self {
        Self {
            key: None,
            guides: Vec::new(),
            font_family: SharedString::default(),
            font_size_bits: 0,
            marker_widths: Vec::new(),
        }
    }
}

thread_local! {
    static CACHE: RefCell<GuidesCache> = RefCell::new(GuidesCache::default());
}

struct LineLead {
    indent: usize,
    first_byte: u8,
}

fn line_lead(text: &Rope, row: usize) -> Option<LineLead> {
    let slice = text.slice_line(row);
    let mut indent = 0usize;
    let mut found_non_indent = false;
    let mut first_byte = 0u8;
    for chunk in slice.chunks() {
        let bytes = chunk.as_bytes();
        let mut ix = 0;
        if !found_non_indent {
            while ix < bytes.len() && matches!(bytes[ix], b' ' | b'\t') {
                indent += 1;
                ix += 1;
            }
            if ix < bytes.len() {
                found_non_indent = true;
                first_byte = bytes[ix];
                if first_byte.is_ascii() && !first_byte.is_ascii_whitespace() {
                    return Some(LineLead { indent, first_byte });
                }
            }
        }
        if found_non_indent && chunk[ix..].chars().any(|c| !c.is_whitespace()) {
            return Some(LineLead { indent, first_byte });
        }
    }
    None
}

fn is_blank_row(text: &Rope, row: usize) -> bool {
    line_lead(text, row).is_none()
}

fn row_marker(text: &Rope, row: usize, first_byte: u8, buf: &mut String) -> Option<Range<usize>> {
    if !matches!(first_byte, b'-' | b'*' | b'+' | b'0'..=b'9') {
        return None;
    }
    buf.clear();
    for chunk in text.slice_line(row).chunks() {
        buf.push_str(chunk);
    }
    list_continuation::marker(buf)
}

fn guides(text: &Rope, rows: Range<usize>) -> Vec<ListGuide> {
    let mut start = rows.start;
    while start > 0
        && rows.start - start < MAX_CONTEXT_ROWS
        && line_lead(text, start).is_none_or(|lead| lead.indent > 0)
    {
        start -= 1;
    }
    let end = (rows.end + MAX_CONTEXT_ROWS).min(text.lines_len());

    struct Open {
        row: usize,
        indent: usize,
        marker: Option<Range<usize>>,
        last_nested: Option<usize>,
    }
    let mut open: Vec<Open> = Vec::new();
    let mut guides = Vec::new();
    let mut close = |item: Open| {
        if let (Some(marker), Some(last)) = (item.marker, item.last_nested)
            && item.row < rows.end
            && last >= rows.start
        {
            guides.push(ListGuide {
                item_row: item.row,
                marker,
                rows: item.row + 1..=last,
            });
        }
    };
    let mut scratch = String::new();
    for row in start..end {
        let Some(lead) = line_lead(text, row) else {
            continue;
        };
        while open.last().is_some_and(|item| item.indent >= lead.indent) {
            close(open.pop().unwrap());
        }
        if open.is_empty() && row >= rows.end {
            break;
        }
        for item in &mut open {
            item.last_nested = Some(row);
        }
        open.push(Open {
            row,
            indent: lead.indent,
            marker: row_marker(text, row, lead.first_byte, &mut scratch),
            last_nested: None,
        });
    }
    open.into_iter().rev().for_each(close);
    guides
}

struct MarkerWidth {
    marker: String,
    width: Pixels,
}

struct PaintedGuide {
    item_row: usize,
    bounds: Bounds<Pixels>,
    around_cursor: bool,
}

fn snap_to_device_pixel(coord: Pixels, scale: f32) -> Pixels {
    (coord * scale).round() / scale
}

pub(crate) fn paint(
    editor: &Entity<EditorState>,
    typography: &Entity<Typography>,
    clip: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let state = editor.read(cx);
    let (Some(text_bounds), Some(visible), Some(line_height)) = (
        state.text_bounds(),
        state.visible_row_range(),
        state.line_height(),
    ) else {
        return;
    };
    if visible.is_empty() {
        return;
    }
    let text = state.text();
    let cursor_row = text.offset_to_point(state.cursor()).row;
    let cache_key = GuidesCacheKey {
        editor_id: editor.entity_id(),
        revision: state.document_revision(),
        start: visible.start,
        end: visible.end,
    };

    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.key != Some(cache_key) {
            cache.guides = guides(text, visible.clone());
            cache.key = Some(cache_key);
        }
        if cache.guides.is_empty() {
            return;
        }

        let laid_out: Vec<(usize, Pixels, Pixels)> = state.laid_out_row_bounds().collect();
        if laid_out.is_empty() {
            return;
        }

        let typography = typography.read(cx);
        let font_family = typography.editor_font(cx);
        let font = gpui_kit::font(font_family.clone());
        let font_size = window.rem_size() * (typography.editor_size(cx) / 16.);
        let font_size_bits = f32::from(font_size).to_bits();
        if cache.font_family != font_family || cache.font_size_bits != font_size_bits {
            cache.font_family = font_family;
            cache.font_size_bits = font_size_bits;
            cache.marker_widths.clear();
        }
        let scale = window.scale_factor();
        let gap = line_height * GUIDE_VERTICAL_GAP_RATIO;
        let origin_y = text_bounds.top();

        let GuidesCache {
            guides,
            marker_widths,
            ..
        } = &mut *cache;

        let mut lines = Vec::with_capacity(guides.len());
        let mut marker_buf = String::new();
        for guide in guides.iter() {
            let first = (*guide.rows.start()).max(visible.start);
            let last = (*guide.rows.end()).min(visible.end - 1);
            let start_ix = laid_out.partition_point(|&(row, _, _)| row < first);
            let mut top: Option<Pixels> = None;
            let mut bottom: Option<Pixels> = None;
            let mut measured_row: Option<usize> = None;
            for &(row, row_top, row_bottom) in &laid_out[start_ix..] {
                if row > last {
                    break;
                }
                if top.is_none() {
                    top = Some(origin_y + row_top);
                }
                bottom = Some(origin_y + row_bottom);
                if measured_row.is_none() && !is_blank_row(text, row) {
                    measured_row = Some(row);
                }
            }
            let (Some(top), Some(bottom), Some(measured_row)) = (top, bottom, measured_row) else {
                continue;
            };
            let Some(left) = state.offset_origin(text.line_start_offset(measured_row) + guide.marker.start)
            else {
                continue;
            };
            let item_start = text.line_start_offset(guide.item_row);
            marker_buf.clear();
            for chunk in text
                .slice(item_start + guide.marker.start..item_start + guide.marker.end)
                .chunks()
            {
                marker_buf.push_str(chunk);
            }
            let marker_width = if let Some(cached) =
                marker_widths.iter().find(|m| m.marker == marker_buf)
            {
                cached.width
            } else {
                let marker = marker_buf.clone();
                let width = window
                    .text_system()
                    .shape_line(
                        SharedString::from(marker.clone()),
                        font_size,
                        &[TextRun {
                            len: marker.len(),
                            font: font.clone(),
                            color: gpui_kit::black(),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        }],
                        None,
                    )
                    .width;
                if marker_widths.len() < MAX_CACHED_MARKER_WIDTHS {
                    marker_widths.push(MarkerWidth { marker, width });
                }
                width
            };

            let mut y_top = top;
            if *guide.rows.start() >= visible.start {
                y_top += gap;
            }
            let mut y_bottom = bottom;
            if *guide.rows.end() < visible.end {
                y_bottom -= gap;
            }
            if y_bottom <= y_top {
                continue;
            }
            let x = snap_to_device_pixel(left.x + marker_width / 2. - px(0.5), scale);
            let bounds = Bounds::new(point(x, y_top), size(px(1.), y_bottom - y_top));
            let around_cursor = (guide.item_row..=*guide.rows.end()).contains(&cursor_row);
            lines.push(PaintedGuide {
                item_row: guide.item_row,
                bounds,
                around_cursor,
            });
        }

        let active = lines
            .iter()
            .filter(|line| line.around_cursor)
            .map(|line| line.item_row)
            .max();
        let theme = cx.theme();
        let (quiet, strong) = (
            theme.border,
            theme.muted_foreground.opacity(ACTIVE_GUIDE_OPACITY),
        );
        window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
            for line in lines {
                let color = if active == Some(line.item_row) {
                    strong
                } else {
                    quiet
                };
                window.paint_quad(fill(line.bounds, color));
            }
        });
    });
}
