use std::ops::Range;
use std::rc::Rc;

use gpui_kit::EntityId;
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::component::input::{Rope, RopeExt as _};

const DEFAULT_LIST_ITEMS: usize = 3;
const MAX_LIST_ITEMS: usize = 50;
const DEFAULT_TABLE_SIZE: usize = 3;
const MAX_TABLE_COLUMNS: usize = 20;
const MAX_TABLE_ROWS: usize = 100;
const PREVIEW_LINES: usize = 8;
const CODE_FENCE_LEN: usize = 3;
const MAX_QUERY_LEN: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    Bullet,
    Numbered,
    Todo,
    Code,
    Link,
    Image,
    Drawing,
    DrawingLink,
    Table,
}

impl Command {
    const ALL: [Command; 9] = [
        Command::Bullet,
        Command::Numbered,
        Command::Todo,
        Command::Code,
        Command::Link,
        Command::Image,
        Command::Drawing,
        Command::DrawingLink,
        Command::Table,
    ];

    fn name(self) -> &'static str {
        match self {
            Command::Bullet => "bullet",
            Command::Numbered => "numbered",
            Command::Todo => "todo",
            Command::Code => "code",
            Command::Link => "link",
            Command::Image => "image",
            Command::Drawing => "drawing",
            Command::DrawingLink => "drawing-link",
            Command::Table => "table",
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Command::Bullet => "Bulleted list",
            Command::Numbered => "Numbered list",
            Command::Todo => "Task list",
            Command::Code => "Code block",
            Command::Link => "Link",
            Command::Image => "Image",
            Command::Drawing => "Excalidraw preview",
            Command::DrawingLink => "Excalidraw link",
            Command::Table => "Table",
        }
    }

    pub(crate) fn group(self) -> u8 {
        match self {
            Command::Bullet | Command::Numbered | Command::Todo | Command::Code => 0,
            Command::Link
            | Command::Image
            | Command::Drawing
            | Command::DrawingLink
            | Command::Table => 1,
        }
    }

    pub(crate) fn icon(self) -> AssetIcon {
        match self {
            Command::Bullet => AssetIcon::List,
            Command::Numbered => AssetIcon::ListOrdered,
            Command::Todo => AssetIcon::ListTodo,
            Command::Code => AssetIcon::Code,
            Command::Link => AssetIcon::Link2,
            Command::Image => AssetIcon::Image,
            Command::Drawing => AssetIcon::Shapes,
            Command::DrawingLink => AssetIcon::ArrowUpRight,
            Command::Table => AssetIcon::Table,
        }
    }

    fn aliases(self) -> &'static [&'static str] {
        match self {
            Command::Drawing => &["excalidraw", "diagram", "whiteboard"],
            Command::DrawingLink => &["excalidraw-link", "diagram-link", "whiteboard-link"],
            _ => &[],
        }
    }

    fn matches(self, name: &str, has_argument: bool) -> bool {
        let mut names = std::iter::once(self.name()).chain(self.aliases().iter().copied());
        if has_argument {
            names.any(|candidate| candidate == name)
        } else {
            names.any(|candidate| candidate.starts_with(name))
        }
    }

    fn hint(self) -> Option<&'static str> {
        match self {
            Command::Bullet => Some("Add a count: `/bullet 5`"),
            Command::Numbered => Some("Add a count: `/numbered 5`"),
            Command::Todo => Some("Add a count: `/todo 5`"),
            Command::Code => Some("Add a language: `/code rust`"),
            Command::Drawing => Some("Add a width: `/drawing 480`"),
            Command::Table => Some("Add a size: `/table 4x5`, columns x rows"),
            Command::Link | Command::Image | Command::DrawingLink => None,
        }
    }

    fn template(self, argument: &str) -> Option<Template> {
        match self {
            Command::Bullet => list(argument, "Bulleted list", |_| "- ".into()),
            Command::Numbered => list(argument, "Numbered list", |ix| format!("{}. ", ix + 1)),
            Command::Todo => list(argument, "Task list", |_| "- [ ] ".into()),
            Command::Code => code(argument),
            Command::Link if argument.is_empty() => {
                Some(Template::fields("Link", "[text](url)", &["text", "url"]))
            }
            Command::Image if argument.is_empty() => Some(Template {
                // EXTERNAL(commonmark): Without a preceding blank line, an image line joins the previous paragraph instead of forming a standalone block.
                blank_line_before: true,
                ..Template::fields("Image", "![alt text](path)", &["alt text", "path"])
            }),
            Command::Drawing => drawing(argument),
            Command::DrawingLink if argument.is_empty() => Some(Template::fields(
                "Excalidraw link",
                "[text](path.excalidraw)",
                &["text", "path"],
            )),
            Command::Link | Command::Image | Command::DrawingLink => None,
            Command::Table => table(argument),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Template {
    argument: Option<String>,
    detail: String,
    text: String,
    selection: Range<usize>,
    placeholders: Vec<Range<usize>>,
    blank_line_before: bool,
}

impl Template {
    fn new(detail: String, text: String, selection: Range<usize>) -> Self {
        Self {
            argument: None,
            detail,
            text,
            selection,
            placeholders: Vec::new(),
            blank_line_before: false,
        }
    }

    fn fields(detail: &str, text: &str, fields: &[&str]) -> Self {
        let mut from = 0;
        let mut ranges = fields.iter().map(|field| {
            let start = from + text[from..].find(field).unwrap_or(0);
            from = start + field.len();
            start..from
        });
        let selection = ranges.next().unwrap_or(0..0);
        let mut template = Self::new(detail.into(), text.into(), selection);
        template.placeholders = ranges.collect();
        template
    }
}

fn list(argument: &str, detail: &str, marker: impl Fn(usize) -> String) -> Option<Template> {
    let count = if argument.is_empty() {
        DEFAULT_LIST_ITEMS
    } else {
        argument
            .parse()
            .ok()
            .filter(|count| (1..=MAX_LIST_ITEMS).contains(count))?
    };
    let items: Vec<String> = (0..count).map(marker).collect();
    let cursor = items[0].len();
    let mut template = Template::new(
        format!("{detail}, {count} items"),
        items.join("\n"),
        cursor..cursor,
    );
    template.argument = (!argument.is_empty()).then(|| count.to_string());
    Some(template)
}

fn code(language: &str) -> Option<Template> {
    if language.contains(char::is_whitespace) || language.contains('`') {
        return None;
    }
    let cursor = if language.is_empty() {
        CODE_FENCE_LEN
    } else {
        CODE_FENCE_LEN + language.len() + 1
    };
    let detail = if language.is_empty() {
        "Code block".into()
    } else {
        format!("Code block, {language}")
    };
    let mut template = Template::new(detail, format!("```{language}\n\n```"), cursor..cursor);
    template.argument = (!language.is_empty()).then(|| language.into());
    Some(template)
}

fn drawing(argument: &str) -> Option<Template> {
    let (detail, text, width) = if argument.is_empty() {
        (
            "Excalidraw preview".into(),
            "![alt text](path.excalidraw)".into(),
            None,
        )
    } else {
        if !argument.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let width: u16 = argument.parse().ok().filter(|&width| width > 0)?;
        (
            format!("Excalidraw preview, {width} px"),
            format!("![alt text|{width}](path.excalidraw)"),
            Some(width.to_string()),
        )
    };
    let mut template = Template::fields(&detail, &text, &["alt text", "path"]);
    template.argument = width;
    // EXTERNAL(commonmark): Without a preceding blank line, an image line joins the previous paragraph instead of forming a standalone block.
    template.blank_line_before = true;
    Some(template)
}

fn table(argument: &str) -> Option<Template> {
    let size = |digits: &str| -> Option<usize> {
        if digits.is_empty() {
            Some(DEFAULT_TABLE_SIZE)
        } else {
            digits.parse().ok()
        }
    };
    let (columns, rows) = match argument.split_once(['x', 'X']) {
        Some((columns, rows)) => (columns, rows),
        None => (argument, ""),
    };
    if argument.starts_with(['x', 'X']) {
        return None;
    }
    let (columns, rows) = (size(columns)?, size(rows)?);
    if !(1..=MAX_TABLE_COLUMNS).contains(&columns) || !(1..=MAX_TABLE_ROWS).contains(&rows) {
        return None;
    }
    let row = |cell: &dyn Fn(usize) -> String| {
        let cells: Vec<String> = (0..columns).map(cell).collect();
        format!("| {} |", cells.join(" | "))
    };
    let headers: Vec<String> = (0..columns)
        .map(|ix| format!("Column {}", ix + 1))
        .collect();
    let mut lines = vec![row(&|ix| headers[ix].clone()), row(&|_| "---".into())];
    lines.extend((0..rows).map(|_| row(&|_| " ".into())));
    let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
    let mut template = Template::fields("", &lines.join("\n"), &headers);
    template.detail = format!("Table, {columns} columns x {rows} rows");
    template.argument = (!argument.is_empty()).then(|| format!("{columns}x{rows}"));
    Some(template)
}

struct Match {
    command: Command,
    label: String,
    template: Template,
}

fn matching(query: &str) -> Vec<Match> {
    let (name, argument) = match query.split_once(' ') {
        Some((name, argument)) => (name, Some(argument.trim())),
        None => (query, None),
    };
    Command::ALL
        .into_iter()
        .filter(|command| command.matches(name, argument.is_some()))
        .filter_map(|command| {
            let template = command.template(argument.unwrap_or(""))?;
            let label = match &template.argument {
                Some(argument) => format!("/{} {argument}", command.name()),
                None => format!("/{}", command.name()),
            };
            Some(Match {
                command,
                label,
                template,
            })
        })
        .collect()
}

fn command_line(command: Command, template: &Template) -> String {
    match &template.argument {
        Some(argument) => format!("/{} {argument}", command.name()),
        None => format!("/{} ", command.name()),
    }
}

fn preview(template: &Template) -> String {
    let mut lines: Vec<&str> = template.text.lines().take(PREVIEW_LINES + 1).collect();
    if lines.len() > PREVIEW_LINES {
        lines.truncate(PREVIEW_LINES);
        lines.push("…");
    }
    lines.join("\n")
}

struct Invocation<'a> {
    start: usize,
    indent: &'a str,
    query: &'a str,
}

fn invocation(line_before_cursor: &str, line_start: usize) -> Option<Invocation<'_>> {
    let trimmed = line_before_cursor.trim_start();
    let indent = &line_before_cursor[..line_before_cursor.len() - trimmed.len()];
    let query = trimmed.strip_prefix('/')?;
    if query.starts_with(' ') || query.matches(' ').count() > 1 || query.len() > MAX_QUERY_LEN {
        return None;
    }
    Some(Invocation {
        start: line_start + indent.len(),
        indent,
        query,
    })
}

pub(crate) fn in_code_block(text: &Rope, row: usize) -> bool {
    if row == 0 {
        return false;
    }
    enum LineState {
        Indent,
        Run { marker: u8, len: usize },
        CheckClosing { marker: u8, len: usize },
        Skip,
    }
    let mut fence: Option<(u8, usize)> = None;
    let mut state = LineState::Indent;
    let finish_line = |fence: &mut Option<(u8, usize)>, state: &mut LineState| {
        match *state {
            LineState::Run { marker, len } if len >= CODE_FENCE_LEN => match *fence {
                None => *fence = Some((marker, len)),
                Some((open, open_len)) if open == marker && len >= open_len => *fence = None,
                Some(_) => {}
            },
            LineState::CheckClosing { marker, len } => {
                if let Some((open, open_len)) = *fence
                    && open == marker
                    && len >= open_len
                {
                    *fence = None;
                }
            }
            _ => {}
        }
        *state = LineState::Indent;
    };

    for chunk in text.slice(..text.line_start_offset(row)).chunks() {
        let bytes = chunk.as_bytes();
        let mut ix = 0;
        while ix < bytes.len() {
            match state {
                LineState::Skip => {
                    if let Some(nl) = bytes[ix..].iter().position(|&b| b == b'\n') {
                        ix += nl + 1;
                        state = LineState::Indent;
                    } else {
                        break;
                    }
                }
                LineState::Indent => {
                    while ix < bytes.len() && matches!(bytes[ix], b' ' | b'\t') {
                        ix += 1;
                    }
                    if ix >= bytes.len() {
                        break;
                    }
                    match bytes[ix] {
                        b'\n' => {
                            ix += 1;
                        }
                        marker @ (b'`' | b'~') => {
                            ix += 1;
                            state = LineState::Run { marker, len: 1 };
                        }
                        _ => {
                            state = LineState::Skip;
                        }
                    }
                }
                LineState::Run { marker, mut len } => {
                    while ix < bytes.len() && bytes[ix] == marker {
                        len += 1;
                        ix += 1;
                    }
                    if ix >= bytes.len() {
                        state = LineState::Run { marker, len };
                        break;
                    }
                    if bytes[ix] == b'\n' {
                        state = LineState::Run { marker, len };
                        finish_line(&mut fence, &mut state);
                        ix += 1;
                    } else if len < CODE_FENCE_LEN {
                        state = LineState::Skip;
                    } else {
                        match fence {
                            None => {
                                fence = Some((marker, len));
                                state = LineState::Skip;
                            }
                            Some((open, open_len)) if open == marker && len >= open_len => {
                                state = LineState::CheckClosing { marker, len };
                            }
                            Some(_) => {
                                state = LineState::Skip;
                            }
                        }
                    }
                }
                LineState::CheckClosing { marker, len } => {
                    let tail = &chunk[ix..];
                    if let Some(nl) = tail.find('\n') {
                        if tail[..nl].chars().all(char::is_whitespace) {
                            state = LineState::CheckClosing { marker, len };
                            finish_line(&mut fence, &mut state);
                        } else {
                            state = LineState::Indent;
                        }
                        ix += nl + 1;
                    } else if tail.chars().all(char::is_whitespace) {
                        break;
                    } else {
                        state = LineState::Skip;
                    }
                }
            }
        }
    }
    finish_line(&mut fence, &mut state);
    fence.is_some()
}

pub(crate) fn for_each_line_above(text: &Rope, row: usize, mut f: impl FnMut(usize, &str)) {
    let mut line = String::new();
    let mut ix = 0;
    for chunk in text.slice(..text.line_start_offset(row)).chunks() {
        for piece in chunk.split_inclusive('\n') {
            line.push_str(piece);
            if piece.ends_with('\n') {
                f(ix, &line);
                line.clear();
                ix += 1;
            }
        }
    }
}

pub(crate) fn step_fence(fence: &mut Option<(char, usize)>, chars: impl Iterator<Item = char>) {
    let mut chars = chars.skip_while(|ch| *ch == ' ' || *ch == '\t').peekable();
    let marker = match chars.peek() {
        Some(&ch @ ('`' | '~')) => ch,
        _ => return,
    };
    let mut len = 0;
    while chars.next_if_eq(&marker).is_some() {
        len += 1;
    }
    if len < CODE_FENCE_LEN {
        return;
    }
    match *fence {
        None => *fence = Some((marker, len)),
        Some((open, open_len)) if open == marker && len >= open_len => {
            if chars.all(char::is_whitespace) {
                *fence = None;
            }
        }
        Some(_) => {}
    }
}

#[derive(Debug, Clone)]
pub(crate) struct MenuItem {
    pub(crate) command_kind: Command,
    pub(crate) label: String,
    pub(crate) matched: usize,
    pub(crate) detail: String,
    pub(crate) preview: String,
    pub(crate) hint: Option<&'static str>,
    range: Range<usize>,
    text: String,
    selection: Range<usize>,
    placeholders: Vec<Range<usize>>,
    command: String,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Edit {
    pub(crate) range: Range<usize>,
    pub(crate) text: String,
    pub(crate) selection: Option<Range<usize>>,
    pub(crate) placeholders: Vec<Range<usize>>,
}

struct OpenMenu {
    editor: EntityId,
    start: usize,
    items: Rc<[MenuItem]>,
    selected: usize,
}

struct Placeholder {
    range: Range<usize>,
    text: String,
}

struct Placeholders {
    editor: EntityId,
    entries: Vec<Placeholder>,
    len: usize,
    cursor: usize,
}

#[derive(Default)]
pub(crate) struct SlashMenu {
    open: Option<OpenMenu>,
    placeholders: Option<Placeholders>,
}

impl SlashMenu {
    pub(crate) fn update(
        &mut self,
        editor: EntityId,
        text: &Rope,
        cursor: usize,
        edited: bool,
    ) -> bool {
        let was_open = self.open.is_some();
        let open_here = self.open.as_ref().is_some_and(|menu| menu.editor == editor);
        let slash_before = cursor > 0 && text.get_byte(cursor - 1) == Some(b'/');
        if !open_here && !(edited && slash_before) {
            return self.open.take().is_some();
        }
        self.open = match items_at(text, cursor) {
            Some(found) if open_here || (edited && found.is_fresh) => Some(OpenMenu {
                editor,
                start: found.start,
                items: found.items.into(),
                selected: 0,
            }),
            _ => None,
        };
        was_open || self.open.is_some()
    }

    pub(crate) fn close(&mut self) -> bool {
        self.open.take().is_some()
    }

    pub(crate) fn shown(&self, editor: EntityId) -> Option<(usize, Rc<[MenuItem]>, usize)> {
        self.open
            .as_ref()
            .filter(|menu| menu.editor == editor && !menu.items.is_empty())
            .map(|menu| (menu.start, menu.items.clone(), menu.selected))
    }

    pub(crate) fn move_selection(&mut self, delta: isize) {
        if let Some(menu) = self.open.as_mut().filter(|menu| !menu.items.is_empty()) {
            let len = menu.items.len() as isize;
            menu.selected = (menu.selected as isize + delta).rem_euclid(len) as usize;
        }
    }

    pub(crate) fn select(&mut self, ix: usize) {
        if let Some(menu) = self.open.as_mut().filter(|menu| ix < menu.items.len()) {
            menu.selected = ix;
        }
    }

    pub(crate) fn accept(&mut self, complete: bool) -> Option<Edit> {
        let menu = self.open.as_ref()?;
        let item = menu.items.get(menu.selected)?;
        let edit = if complete {
            Edit {
                range: item.range.clone(),
                text: item.command.clone(),
                selection: None,
                placeholders: Vec::new(),
            }
        } else {
            let start = item.range.start;
            let shift = |range: &Range<usize>| start + range.start..start + range.end;
            let selected = (!item.selection.is_empty()).then_some(&item.selection);
            Edit {
                range: item.range.clone(),
                text: item.text.clone(),
                selection: Some(shift(&item.selection)),
                placeholders: selected
                    .into_iter()
                    .chain(&item.placeholders)
                    .map(shift)
                    .collect(),
            }
        };
        if !complete {
            self.open = None;
        }
        Some(edit)
    }

    pub(crate) fn track_placeholders(
        &mut self,
        editor: EntityId,
        text: &Rope,
        cursor: usize,
        placeholders: Vec<Range<usize>>,
    ) {
        let entries: Vec<_> = placeholders
            .into_iter()
            .map(|range| Placeholder {
                text: text.slice(range.clone()).to_string(),
                range,
            })
            .collect();
        self.placeholders = (!entries.is_empty()).then(|| Placeholders {
            editor,
            entries,
            len: text.len(),
            cursor,
        });
    }

    pub(crate) fn touch_placeholder(
        &mut self,
        editor: EntityId,
        text: &Rope,
        cursor: usize,
        selection: Range<usize>,
        click: bool,
    ) -> Option<Range<usize>> {
        let placeholders = self.placeholders.as_mut()?;
        if placeholders.editor != editor {
            self.placeholders = None;
            return None;
        }
        let delta = text.len() as isize - placeholders.len as isize;
        let edit_end = cursor as isize - delta;
        for entry in &mut placeholders.entries {
            if entry.range.start as isize >= edit_end {
                entry.range.start = (entry.range.start as isize + delta) as usize;
                entry.range.end = (entry.range.end as isize + delta) as usize;
            }
        }
        placeholders.entries.retain(|entry| {
            entry.range.end <= text.len()
                && text.is_char_boundary(entry.range.start)
                && text.is_char_boundary(entry.range.end)
                && text
                    .slice(entry.range.clone())
                    .chars()
                    .eq(entry.text.chars())
        });
        let moved = delta == 0 && cursor != placeholders.cursor;
        let previous = std::mem::replace(&mut placeholders.cursor, cursor);
        placeholders.len = text.len();
        let entered = placeholders
            .entries
            .iter()
            .map(|entry| entry.range.clone())
            .find(|range| range.contains(&cursor) || range.end == cursor)
            .filter(|range| {
                moved
                    && selection.is_empty()
                    && (click || !(range.start..=range.end).contains(&previous))
            });
        if placeholders.entries.is_empty() {
            self.placeholders = None;
        }
        entered
    }
}

struct SlashItems {
    start: usize,
    is_fresh: bool,
    items: Vec<MenuItem>,
}

fn items_at(text: &Rope, cursor: usize) -> Option<SlashItems> {
    let point = text.offset_to_point(cursor);
    let line_start = text.line_start_offset(point.row);
    let line = text.slice(line_start..cursor).to_string();
    let invocation = invocation(&line, line_start)?;
    let line_end = text.line_end_offset(point.row);
    if text
        .slice(cursor..line_end)
        .chars()
        .any(|ch| !ch.is_whitespace())
        || in_code_block(text, point.row)
    {
        return None;
    }
    let after_text = point.row > 0
        && text
            .slice_line(point.row - 1)
            .chars()
            .any(|ch| !ch.is_whitespace());
    let typed = text.slice(invocation.start..cursor).to_string();

    let items = matching(invocation.query)
        .into_iter()
        .map(
            |Match {
                 command,
                 label,
                 template,
             }| {
                let (start, prefix) = if template.blank_line_before && after_text {
                    (line_start, format!("\n{}", invocation.indent))
                } else {
                    (invocation.start, String::new())
                };
                let indent = format!("\n{}", invocation.indent);
                let new_text = format!("{prefix}{}", template.text.replace('\n', &indent));
                let kept = text.slice(start..invocation.start).to_string();
                let place = |range: &Range<usize>| {
                    let range = indented(&template.text, range.clone(), invocation.indent);
                    range.start + prefix.len()..range.end + prefix.len()
                };
                let matched = label
                    .char_indices()
                    .zip(typed.chars())
                    .take_while(|((_, a), b)| a == b)
                    .last()
                    .map_or(0, |((ix, ch), _)| ix + ch.len_utf8());
                MenuItem {
                    command_kind: command,
                    matched,
                    detail: template.detail.clone(),
                    preview: preview(&template),
                    hint: template
                        .argument
                        .is_none()
                        .then(|| command.hint())
                        .flatten(),
                    range: start..cursor,
                    text: new_text,
                    selection: place(&template.selection),
                    placeholders: template.placeholders.iter().map(place).collect(),
                    command: format!("{kept}{}", command_line(command, &template)),
                    label,
                }
            },
        )
        .collect();
    Some(SlashItems {
        start: invocation.start,
        is_fresh: invocation.query.is_empty(),
        items,
    })
}

fn indented(text: &str, selection: Range<usize>, indent: &str) -> Range<usize> {
    let shift = text[..selection.start].matches('\n').count() * indent.len();
    selection.start + shift..selection.end + shift
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    fn labels(query: &str) -> Vec<String> {
        matching(query).into_iter().map(|m| m.label).collect()
    }

    #[test]
    fn names_match_by_prefix() {
        assert_eq!(labels("t"), ["/todo", "/table"]);
        assert_eq!(labels("").len(), Command::ALL.len());
        assert!(labels("x").is_empty());
    }

    #[test]
    fn arguments_need_the_full_name() {
        assert_eq!(labels("table 4x5"), ["/table 4x5"]);
        assert!(labels("tab 4x5").is_empty());
        assert!(labels("table 0x2").is_empty());
        assert!(labels("table x2").is_empty());
        assert!(labels("link x").is_empty());
    }

    #[test]
    fn partial_sizes_complete_with_defaults() {
        assert_eq!(labels("table 4"), ["/table 4x3"]);
        assert_eq!(labels("table 4x"), ["/table 4x3"]);
        assert_eq!(labels("table "), ["/table"]);
        assert_eq!(labels("bullet 5"), ["/bullet 5"]);
    }

    #[test]
    fn lists_insert_several_items() {
        let template = Command::Numbered.template("").unwrap();
        assert_eq!(template.text, "1. \n2. \n3. ");
        assert_eq!(template.selection, 3..3);
        assert_eq!(Command::Todo.template("2").unwrap().text, "- [ ] \n- [ ] ");
        assert!(Command::Bullet.template("0").is_none());
    }

    #[test]
    fn table_selects_the_first_header() {
        let template = Command::Table.template("2x1").unwrap();
        assert_eq!(
            template.text,
            "| Column 1 | Column 2 |\n| --- | --- |\n|   |   |"
        );
        assert_eq!(&template.text[template.selection], "Column 1");
    }

    #[test]
    fn code_cursor_waits_for_language_or_content() {
        assert_eq!(Command::Code.template("").unwrap().selection, 3..3);
        let template = Command::Code.template("rust").unwrap();
        assert_eq!(template.text, "```rust\n\n```");
        assert_eq!(template.selection, 8..8);
    }

    #[test]
    fn preview_cuts_long_templates_and_hints_at_arguments() {
        let preview = preview(&Command::Bullet.template("20").unwrap());
        assert_eq!(preview.matches("- ").count(), PREVIEW_LINES);
        assert!(preview.ends_with('…'));
        let rope = Rope::from("/table");
        let items = items_at(&rope, rope.len()).unwrap().items;
        assert_eq!(items[0].hint, Command::Table.hint());
        let rope = Rope::from("/table 4");
        let items = items_at(&rope, rope.len()).unwrap().items;
        assert_eq!(items[0].hint, None);
    }

    #[test]
    fn only_a_slash_after_indentation_invokes() {
        assert_eq!(
            invocation("  /tab", 10).map(|i| (i.start, i.indent, i.query)),
            Some((12, "  ", "tab"))
        );
        assert!(invocation("see a/b", 0).is_none());
        assert!(invocation("/ table", 0).is_none());
    }

    #[test]
    fn fenced_code_blocks_are_skipped() {
        let text = Rope::from("```\n/tab\n```\n/tab");
        assert!(in_code_block(&text, 1));
        assert!(!in_code_block(&text, 3));
    }

    #[test]
    fn tab_writes_out_the_command() {
        let line = |query: &str| {
            matching(query)
                .into_iter()
                .map(|m| command_line(m.command, &m.template))
                .collect::<Vec<_>>()
        };
        assert_eq!(line("ta"), ["/table "]);
        assert_eq!(line("table 4"), ["/table 4x3"]);
        assert_eq!(line("link "), ["/link "]);
    }

    fn editor() -> EntityId {
        EntityId::from(1u64)
    }

    fn typed(before: &str, after: &str) -> SlashMenu {
        let mut menu = SlashMenu::default();
        let text = Rope::from(before);
        menu.update(editor(), &text, text.len(), true);
        let text = Rope::from(format!("{before}{after}").as_str());
        menu.update(editor(), &text, text.len(), true);
        menu
    }

    #[test]
    fn a_typed_slash_opens_the_menu_and_leaving_closes_it() {
        let mut menu = SlashMenu::default();
        let text = Rope::from("/");
        assert!(!menu.update(editor(), &text, 1, false));
        assert!(menu.update(editor(), &text, 1, true));
        assert_eq!(menu.shown(editor()).unwrap().1.len(), Command::ALL.len());

        let text = Rope::from("/x");
        menu.update(editor(), &text, 2, true);
        assert!(menu.shown(editor()).is_none(), "no match hides the menu");
        let text = Rope::from("/t");
        menu.update(editor(), &text, 2, true);
        assert_eq!(
            menu.shown(editor()).unwrap().1.len(),
            2,
            "and it comes back"
        );

        let text = Rope::from("/t b c");
        menu.update(editor(), &text, 6, true);
        assert!(menu.shown(editor()).is_none());
        menu.update(editor(), &Rope::from("/t"), 2, true);
        assert!(menu.shown(editor()).is_none(), "closed until a new `/`");
    }

    #[test]
    fn selection_wraps_around() {
        let mut menu = typed("/", "t");
        menu.move_selection(-1);
        assert_eq!(menu.shown(editor()).unwrap().2, 1);
        menu.move_selection(1);
        assert_eq!(menu.shown(editor()).unwrap().2, 0);
    }

    #[test]
    fn enter_inserts_the_template_and_tab_writes_out_the_command() {
        let mut menu = typed("  /", "li");
        assert_eq!(
            menu.accept(true),
            Some(Edit {
                range: 2..5,
                text: "/link ".into(),
                selection: None,
                placeholders: vec![],
            })
        );
        assert!(menu.shown(editor()).is_some(), "Tab keeps the menu open");
        assert_eq!(
            menu.accept(false),
            Some(Edit {
                range: 2..5,
                text: "[text](url)".into(),
                selection: Some(3..7),
                placeholders: vec![3..7, 9..12],
            })
        );
        assert!(menu.shown(editor()).is_none());
    }

    #[test]
    fn images_after_text_start_a_paragraph() {
        let mut menu = typed("prose\n/", "image");
        assert_eq!(
            menu.accept(false),
            Some(Edit {
                range: 6..12,
                text: "\n![alt text](path)".into(),
                selection: Some(9..17),
                placeholders: vec![9..17, 19..23],
            })
        );
    }

    #[test]
    fn drawing_commands_insert_embed_and_link_templates() {
        assert_eq!(labels("dr"), ["/drawing", "/drawing-link"]);
        assert_eq!(labels("excalidraw"), ["/drawing", "/drawing-link"]);
        assert_eq!(labels("excalidraw "), ["/drawing"]);
        assert_eq!(labels("excalidraw-link "), ["/drawing-link"]);
        assert_eq!(labels("diagram"), ["/drawing", "/drawing-link"]);
        assert_eq!(labels("whiteboard"), ["/drawing", "/drawing-link"]);
        assert_eq!(labels("excalidraw 480"), ["/drawing 480"]);
        assert_eq!(labels("excalidraw-l"), ["/drawing-link"]);
        assert!(labels("ex 480").is_empty());
        assert!(labels("dr 480").is_empty());
        assert!(labels("drawing 0").is_empty());
        assert!(labels("drawing +480").is_empty());
        assert!(labels("drawing 99999").is_empty());
        assert!(labels("drawing-link 480").is_empty());

        let rope = Rope::from("/drawing");
        let items = items_at(&rope, rope.len()).unwrap().items;
        assert_eq!(items[0].hint, Command::Drawing.hint());
        assert_eq!(items[1].hint, None);
        let rope = Rope::from("/drawing 480");
        let items = items_at(&rope, rope.len()).unwrap().items;
        assert_eq!(items[0].hint, None);

        let mut menu = typed("prose\n  /", "ex");
        assert_eq!(
            menu.accept(true),
            Some(Edit {
                range: 6..11,
                text: "  /drawing ".into(),
                selection: None,
                placeholders: vec![],
            })
        );
        let mut menu = typed("/", "excalidraw 480");
        assert_eq!(
            menu.accept(true),
            Some(Edit {
                range: 0..15,
                text: "/drawing 480".into(),
                selection: None,
                placeholders: vec![],
            })
        );

        let mut menu = typed("prose\n/", "drawing");
        assert_eq!(
            menu.accept(false),
            Some(Edit {
                range: 6..14,
                text: "\n![alt text](path.excalidraw)".into(),
                selection: Some(9..17),
                placeholders: vec![9..17, 19..23],
            })
        );

        let mut menu = typed("/", "drawing 480");
        assert_eq!(
            menu.accept(false),
            Some(Edit {
                range: 0..12,
                text: "![alt text|480](path.excalidraw)".into(),
                selection: Some(2..10),
                placeholders: vec![2..10, 16..20],
            })
        );

        let mut menu = typed("prose\n/", "drawing-link");
        assert_eq!(
            menu.accept(false),
            Some(Edit {
                range: 6..19,
                text: "[text](path.excalidraw)".into(),
                selection: Some(7..11),
                placeholders: vec![7..11, 13..17],
            })
        );

        let mut menu = SlashMenu::default();
        let text = Rope::from("![alt text](path.excalidraw)");
        menu.track_placeholders(editor(), &text, 10, vec![2..10, 12..16]);
        let text = Rope::from("![Flow](path.excalidraw)");
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 6, 6..6, false),
            None
        );
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 8, 8..8, false),
            Some(8..12)
        );
        assert_eq!(&text.slice(8..12).to_string(), "path");
    }

    #[test]
    fn table_headers_after_the_first_are_placeholders() {
        let template = Command::Table.template("3x1").unwrap();
        let words: Vec<_> = template
            .placeholders
            .iter()
            .map(|range| &template.text[range.clone()])
            .collect();
        assert_eq!(words, ["Column 2", "Column 3"]);
    }

    fn link_inserted() -> (SlashMenu, Rope) {
        let mut menu = SlashMenu::default();
        let text = Rope::from("[text](url)");
        menu.track_placeholders(editor(), &text, 5, vec![1..5, 7..10]);
        (menu, text)
    }

    #[test]
    fn moving_into_a_placeholder_selects_it() {
        let (mut menu, text) = link_inserted();
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 5, 5..5, false),
            None
        );
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 6, 6..6, false),
            None
        );
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 7, 7..7, false),
            Some(7..10)
        );
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 10, 7..10, false),
            None
        );
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 11, 11..11, false),
            None
        );
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 1, 1..1, false),
            Some(1..5)
        );
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 3, 3..3, true),
            Some(1..5)
        );
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 11, 11..11, false),
            None
        );
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 9, 9..9, false),
            Some(7..10)
        );
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 2, 2..2, false),
            Some(1..5)
        );
    }

    #[test]
    fn placeholders_follow_edits_before_them() {
        let (mut menu, _) = link_inserted();
        let text = Rope::from("[Note docs](url)");
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 10, 10..10, false),
            None
        );
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 12, 12..12, false),
            Some(12..15)
        );
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 16, 16..16, false),
            None
        );
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 3, 3..3, false),
            None
        );
    }

    #[test]
    fn edits_to_a_placeholder_or_a_selection_onto_it_leave_it() {
        let (mut menu, _) = link_inserted();
        let text = Rope::from("[Note](uxrl)");
        menu.touch_placeholder(editor(), &text, 9, 9..9, false);
        assert!(menu.placeholders.is_none(), "an edited placeholder is text");

        let (mut menu, text) = link_inserted();
        assert_eq!(
            menu.touch_placeholder(editor(), &text, 8, 3..8, false),
            None
        );
    }

    #[test]
    fn indentation_continues_on_each_line() {
        assert_eq!(indented("- \n- ", 5..5, "  "), 7..7);
        assert_eq!(indented("- \n- ", 2..2, "  "), 2..2);
    }
}
