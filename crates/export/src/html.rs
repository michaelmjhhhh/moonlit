use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;

use base64::Engine as _;
use markdown::{CalloutTone, MarkdownEvent, Property, TocEntry};
use pulldown_cmark::{CowStr, Event, Tag, TagEnd};

use crate::diagrams::{Diagram, ExportWarnings, Item, Items};
use crate::{
    ACCENT, CALLOUT_HIGHLIGHT_OPACITY, CALLOUT_OPACITY, ExportFormat, ExportSource, ExportStyle,
    HIGHLIGHT_OPACITY, images, tint, tone_color,
};

const TEXT_FALLBACKS: &str = "-apple-system, BlinkMacSystemFont, \"Helvetica Neue\", sans-serif";
const CODE_FALLBACKS: &str = "ui-monospace, Menlo, monospace";
const IMAGE_CACHE_MAX_BYTES: usize = 16 * 1024 * 1024;
const DIAGRAM_PREFIX: &str = r#"<img src="data:image/svg+xml;base64,"#;

pub fn render_html(source: &ExportSource, style: &ExportStyle) -> String {
    render(Items::markdown(source, style, ExportFormat::Html)).0
}

pub(crate) fn render(items: Items<'_>) -> (String, ExportWarnings) {
    let style = items.style;
    let mut page = String::with_capacity(4096);
    page.push_str("<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n");
    page.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    page.push_str("<meta name=\"generator\" content=\"Moonlit\">\n<title>");
    page.push_str(&escape_html(items.title));
    page.push_str("</title>\n<style>\n");
    page.push_str(&stylesheet(style));
    page.push_str("</style>\n</head>\n<body>\n<main>\n");
    let mut events = Events {
        inner: items,
        footnotes: markdown::FootnoteNumbers::default(),
        image_cache: HashMap::new(),
        image_cache_bytes: 0,
    };
    pulldown_cmark::html::push_html(&mut page, group_diagram_headings(&mut events));
    page.push_str("</main>\n</body>\n</html>\n");
    (page, events.inner.warnings)
}

// EXTERNAL(webkit): Printed headings can separate from the next image despite break-after: avoid.
fn group_diagram_headings<'a>(
    events: impl Iterator<Item = Event<'a>>,
) -> impl Iterator<Item = Event<'a>> {
    let mut events = events.peekable();
    let mut pending = VecDeque::new();
    std::iter::from_fn(move || {
        if let Some(event) = pending.pop_front() {
            return Some(event);
        }
        let event = events.next()?;
        if !matches!(event, Event::Start(Tag::Heading { .. })) {
            return Some(event);
        }
        pending.push_back(event);
        for event in events.by_ref() {
            let end = matches!(event, Event::End(TagEnd::Heading(_)));
            pending.push_back(event);
            if end {
                break;
            }
        }
        let paragraph = events.next_if(|e| matches!(e, Event::Start(Tag::Paragraph)));
        let inline = paragraph.is_some();
        pending.extend(paragraph);
        let Some(image) = events.next_if(|e| {
            matches!(e,
                Event::Html(tag) | Event::InlineHtml(tag) if tag.starts_with(DIAGRAM_PREFIX)
            )
        }) else {
            return pending.pop_front();
        };
        pending.push_back(image);
        if inline {
            let Some(end) = events.next_if(|e| matches!(e, Event::End(TagEnd::Paragraph))) else {
                return pending.pop_front();
            };
            pending.push_back(end);
        }
        pending.push_back(Event::Html("</div>\n".into()));
        Some(Event::Html("<div class=\"diagram-section\">\n".into()))
    })
}

struct Events<'a> {
    inner: Items<'a>,
    // EXTERNAL(pulldown-cmark): Matches `[^Note]` and `[^note]:` case-insensitively but emits original spellings, breaking HTML ids unless canonicalized.
    footnotes: markdown::FootnoteNumbers,
    image_cache: HashMap<String, Option<String>>,
    image_cache_bytes: usize,
}

impl<'a> Iterator for Events<'a> {
    type Item = Event<'a>;

    fn next(&mut self) -> Option<Event<'a>> {
        let event = match self.inner.next()? {
            Item::Markdown(event) => event,
            Item::Image { url, title, alt } => {
                return Some(Event::InlineHtml(self.image_tag(&url, &title, &alt).into()));
            }
            Item::Diagram(diagram) => {
                let tag = diagram_tag(&diagram);
                return Some(if diagram.block {
                    Event::Html(tag.into())
                } else {
                    Event::InlineHtml(tag.into())
                });
            }
            Item::MermaidSource(source) => {
                return Some(Event::Html(
                    format!(
                        r#"<pre><code class="language-mermaid">{}</code></pre>"#,
                        escape_html(&source)
                    )
                    .into(),
                ));
            }
            Item::MissingDrawing(alt) => {
                return Some(Event::InlineHtml(
                    format!("<em>Drawing unavailable ({})</em>", escape_html(&alt)).into(),
                ));
            }
        };
        let event = match event {
            MarkdownEvent::Event(event) => event,
            MarkdownEvent::StartHighlight => return Some(Event::InlineHtml("<mark>".into())),
            MarkdownEvent::EndHighlight => return Some(Event::InlineHtml("</mark>".into())),
            MarkdownEvent::StartCallout(kind) => {
                return Some(Event::Html(
                    format!(
                        "<div class=\"callout {}\" data-callout=\"{}\">\n<p class=\"callout-title\">",
                        CalloutTone::of(&kind).name(),
                        escape_html(&kind)
                    )
                    .into(),
                ));
            }
            MarkdownEvent::EndCalloutTitle => return Some(Event::Html("</p>\n".into())),
            MarkdownEvent::EndCallout => return Some(Event::Html("</div>\n".into())),
            MarkdownEvent::FrontMatter(properties) => {
                return Some(Event::Html(properties_table(&properties).into()));
            }
            MarkdownEvent::TableOfContents(entries) => {
                return Some(Event::Html(contents(&entries).into()));
            }
        };
        Some(match event {
            Event::Start(Tag::HtmlBlock) => Event::Html("<pre class=\"html-source\">".into()),
            Event::End(TagEnd::HtmlBlock) => Event::Html("</pre>\n".into()),
            Event::Html(html) => Event::Text(html),
            Event::InlineHtml(html) => Event::Code(html),
            Event::SoftBreak => Event::HardBreak,
            Event::TaskListMarker(done) => Event::InlineHtml(CowStr::Borrowed(if done {
                "<span class=\"task done\">\u{2611}</span> "
            } else {
                "<span class=\"task\">\u{2610}</span> "
            })),
            Event::FootnoteReference(label) => {
                Event::FootnoteReference(self.footnotes.first_spelling(&label).to_string().into())
            }
            Event::Start(Tag::FootnoteDefinition(label)) => Event::Start(Tag::FootnoteDefinition(
                self.footnotes.first_spelling(&label).to_string().into(),
            )),
            event => event,
        })
    }
}

fn diagram_tag(diagram: &Diagram) -> String {
    let (width, height) = diagram.dimensions();
    let class = if diagram.block {
        "diagram diagram-block"
    } else {
        "diagram"
    };
    let mut tag = String::with_capacity(diagram.bytes.len() * 4 / 3 + 256);
    tag.push_str(DIAGRAM_PREFIX);
    base64::engine::general_purpose::STANDARD.encode_string(diagram.bytes.as_slice(), &mut tag);
    let _ = write!(
        tag,
        r#"" class="{class}" alt="{}" style="--aspect: {}""#,
        escape_html(&diagram.alt),
        width / height
    );
    if let Some(width) = diagram.width {
        let _ = write!(tag, r#" width="{width}""#);
    }
    if !diagram.title.is_empty() {
        let _ = write!(tag, r#" title="{}""#, escape_html(&diagram.title));
    }
    tag.push('>');
    tag
}

fn properties_table(properties: &[Property]) -> String {
    let mut table = String::from("<table class=\"properties\">\n<tbody>\n");
    for property in properties {
        let value = escape_html(property.value()).replace('\n', "<br>");
        let _ = writeln!(
            table,
            "<tr><th scope=\"row\">{}</th><td>{value}</td></tr>",
            escape_html(property.key())
        );
    }
    table.push_str("</tbody>\n</table>\n");
    table
}

fn contents(entries: &[TocEntry]) -> String {
    if entries.is_empty() {
        return String::new();
    }
    let mut html = String::from("<nav class=\"toc\">\n<p class=\"toc-title\">Contents</p>\n<ul>\n");
    let depths = markdown::indent_levels(entries.iter().map(TocEntry::level));
    let mut open = 0usize;
    for (ix, (entry, depth)) in entries.iter().zip(depths).enumerate() {
        if ix > 0 {
            if depth > open {
                debug_assert_eq!(depth, open + 1);
                html.push_str("\n<ul>\n");
            } else {
                html.push_str("</li>\n");
                for _ in depth..open {
                    html.push_str("</ul>\n</li>\n");
                }
            }
        }
        let _ = write!(
            html,
            "<li><a href=\"#{}\">{}</a>",
            escape_html(entry.anchor()),
            escape_html(entry.text())
        );
        open = depth;
    }
    html.push_str("</li>\n");
    for _ in 0..open {
        html.push_str("</ul>\n</li>\n");
    }
    html.push_str("</ul>\n</nav>\n");
    html
}

impl Events<'_> {
    fn image_tag(&mut self, url: &str, title: &str, alt: &str) -> String {
        let uncached;
        let data_uri = if let Some(cached) = self.image_cache.get(url) {
            cached.as_deref()
        } else {
            let encoded = images::load(url, self.inner.base_dir).map(|image| {
                let mut uri = String::with_capacity(image.bytes.len() * 4 / 3 + 32);
                uri.push_str("data:");
                uri.push_str(image.mime);
                uri.push_str(";base64,");
                base64::engine::general_purpose::STANDARD.encode_string(&image.bytes, &mut uri);
                uri
            });
            let entry_bytes = encoded.as_ref().map_or(0, String::len);
            if self.image_cache_bytes.saturating_add(entry_bytes) <= IMAGE_CACHE_MAX_BYTES {
                self.image_cache_bytes += entry_bytes;
                self.image_cache
                    .entry(url.to_string())
                    .or_insert(encoded)
                    .as_deref()
            } else {
                uncached = encoded;
                uncached.as_deref()
            }
        };
        let extra = data_uri.map_or(url.len(), str::len) + alt.len() + title.len() + 48;
        let mut tag = String::with_capacity(extra);
        tag.push_str("<img src=\"");
        match data_uri {
            Some(uri) => {
                tag.push_str(uri);
                tag.push('"');
            }
            None => {
                tag.push_str(&escape_html(url));
                tag.push('"');
            }
        }
        tag.push_str(" alt=\"");
        tag.push_str(&escape_html(alt));
        tag.push('"');
        if !title.is_empty() {
            tag.push_str(" title=\"");
            tag.push_str(&escape_html(title));
            tag.push('"');
        }
        tag.push('>');
        tag
    }
}

fn stylesheet(style: &ExportStyle) -> String {
    let text_font = font_stack(style.text_font.as_deref(), TEXT_FALLBACKS);
    let code_font = font_stack(style.code_font.as_deref(), CODE_FALLBACKS);
    let size = style.text_size_pt();
    let highlight = tint(ACCENT, HIGHLIGHT_OPACITY);
    let mut sheet = format!(
        r#":root {{ color-scheme: light; }}
html {{ -webkit-text-size-adjust: 100%; text-size-adjust: 100%; }}
body {{ margin: 0; background: #ffffff; color: #1f2023; font-family: {text_font}; font-size: {size}pt; line-height: 1.6; overflow-wrap: break-word; -webkit-print-color-adjust: exact; print-color-adjust: exact; }}
main {{ max-width: 40em; margin: 0 auto; padding: 3em 2em 4em; }}
h1, h2, h3, h4, h5, h6 {{ margin: 1.5em 0 0.5em; line-height: 1.25; font-weight: 700; color: #111216; }}
h1 {{ font-size: 2em; }}
h2 {{ font-size: 1.5em; }}
h3 {{ font-size: 1.25em; }}
h4 {{ font-size: 1.0625em; }}
h5 {{ font-size: 1em; }}
h6 {{ font-size: 0.875em; color: #5c5f68; }}
main > :first-child, main > .diagram-section:first-child > :first-child {{ margin-top: 0; }}
p, ul, ol, blockquote, pre, table, dl {{ margin: 0 0 1em; }}
ul, ol {{ padding-left: 1.6em; }}
li + li {{ margin-top: 0.25em; }}
li > ul, li > ol {{ margin: 0.25em 0 0; }}
li:has(> .task), li:has(> p > .task) {{ list-style: none; }}
li:has(> .task.done), li:has(> p > .task.done) {{ color: #8a8d97; }}
.task {{ display: inline-block; width: 1.2em; margin-left: -1.2em; }}
a {{ color: #2f62b8; text-decoration: underline; text-underline-offset: 0.15em; }}
code, kbd, samp, pre {{ font-family: {code_font}; font-size: 0.875em; }}
:not(pre) > code {{ padding: 0.1em 0.3em; border-radius: 4px; background: #f1f1f4; }}
pre {{ padding: 0.75em 1em; border: 1px solid #e3e3e8; border-radius: 6px; background: #f7f7f9; line-height: 1.45; overflow-x: auto; white-space: pre-wrap; }}
pre code {{ font-size: 1em; padding: 0; background: none; }}
blockquote {{ margin-left: 0; margin-right: 0; padding-left: 1em; border-left: 3px solid #c9cad0; color: #5c5f68; }}
table {{ border-collapse: collapse; }}
table:has(img.diagram) {{ table-layout: fixed; width: 100%; overflow-wrap: anywhere; }}
th, td {{ padding: 0.4em 0.75em; border: 1px solid #e3e3e8; }}
th {{ background: #f4f4f6; font-weight: 600; }}
img {{ max-width: 100%; height: auto; }}
img.diagram {{ vertical-align: middle; }}
img.diagram-block {{ display: block; margin: 0 auto 1em; }}
@media screen {{
  main:has(> img.diagram-block:only-child) {{ max-width: none; padding: clamp(1em, 3vw, 2em); }}
  main > img.diagram-block:only-child {{ margin-bottom: 0; }}
}}
hr {{ margin: 2em 0; border: 0; border-top: 1px solid #e3e3e8; }}
pre.html-source {{ padding: 0; border: 0; background: none; color: #8a8d97; }}
.footnote-definition {{ font-size: 0.875em; color: #5c5f68; }}
.footnote-definition p {{ display: inline; }}
mark {{ padding: 0.05em 0.15em; border-radius: 3px; background: #{highlight:06x}; color: inherit; }}
.callout {{ margin: 0 0 1em; padding: 0.75em 1em; border-radius: 8px; }}
.callout-title {{ margin: 0 0 0.35em; font-weight: 600; }}
.callout > :last-child {{ margin-bottom: 0; }}
table.properties {{ width: 100%; margin: 0 0 1.5em; border-bottom: 1px solid #e3e3e8; font-size: 0.8125em; line-height: 1.5; }}
table.properties th, table.properties td {{ padding: 0 0 0.25em; border: 0; background: none; text-align: left; vertical-align: top; }}
table.properties th {{ width: 7rem; padding-right: 1rem; font-weight: 400; color: #5c5f68; overflow-wrap: anywhere; }}
table.properties tr:last-child > * {{ padding-bottom: 1em; }}
nav.toc {{ margin: 0 0 1.5em; }}
nav.toc .toc-title {{ margin: 0 0 0.25em; font-size: 0.875em; font-weight: 600; color: #5c5f68; }}
nav.toc ul {{ margin: 0; padding-left: 1.25em; list-style: none; }}
nav.toc > ul {{ padding-left: 0; }}
nav.toc li + li, nav.toc li > ul {{ margin-top: 0.15em; }}
nav.toc a {{ text-decoration: none; }}
@media print {{
  main {{ max-width: none; padding: 0; }}
  main > :last-child {{ margin-bottom: 0; }}
  pre, blockquote, tr, img, .callout {{ break-inside: avoid; }}
  .diagram-section {{ display: inline-block; vertical-align: top; width: 100%; --diagram-space: 4em; }}
  .diagram-section > :first-child {{ margin-top: 0.8em; }}
  .diagram-section > :last-child {{ margin-bottom: 0; }}
  .diagram-section + p {{ margin-top: 0.8em; }}
  img.diagram {{ max-width: min(100%, calc(max(1em, 100vh - var(--diagram-space, 2em)) * var(--aspect))); page-break-inside: avoid; }}
  h1, h2, h3, h4, h5, h6 {{ break-after: avoid; break-inside: avoid; }}
}}
"#
    );
    for tone in [
        CalloutTone::Note,
        CalloutTone::Tip,
        CalloutTone::Success,
        CalloutTone::Question,
        CalloutTone::Warning,
        CalloutTone::Danger,
        CalloutTone::Quote,
    ] {
        let color = tone_color(tone);
        let _ = writeln!(
            sheet,
            ".callout.{name} {{ background: #{panel:06x}; }}\n.callout.{name} > .callout-title {{ color: #{color:06x}; }}\n.callout.{name} mark {{ background: #{mark:06x}; }}",
            name = tone.name(),
            panel = tint(color, CALLOUT_OPACITY),
            mark = tint(color, CALLOUT_HIGHLIGHT_OPACITY),
        );
    }
    sheet
}

fn font_stack(family: Option<&str>, fallbacks: &str) -> String {
    match family {
        Some(family) => {
            let mut quoted = String::from("\"");
            for c in family.chars() {
                match c {
                    '"' | '\\' => {
                        quoted.push('\\');
                        quoted.push(c);
                    }
                    // EXTERNAL(html): Escape `<` inside `<style>` so a font name cannot close the element.
                    '<' => quoted.push_str("\\3C "),
                    c if c.is_control() => {}
                    c => quoted.push(c),
                }
            }
            quoted.push_str("\", ");
            quoted.push_str(fallbacks);
            quoted
        }
        None => fallbacks.to_string(),
    }
}

pub(crate) fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            c => escaped.push(c),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn export(markdown: &str, style: &ExportStyle) -> String {
        render_html(
            &ExportSource {
                markdown,
                title: "Notes",
                base_dir: None,
            },
            style,
        )
    }

    #[test]
    fn sets_the_configured_fonts_and_size() {
        let style = ExportStyle {
            text_font: Some("Iowan Old Style".into()),
            text_size_px: 18.,
            code_font: Some("JetBrains Mono".into()),
            ..ExportStyle::default()
        };
        let html = export("Hello `code`", &style);
        assert!(html.contains("font-family: \"Iowan Old Style\", -apple-system"));
        assert!(html.contains("font-size: 13.5pt"));
        assert!(html.contains("font-family: \"JetBrains Mono\", ui-monospace"));
    }

    #[test]
    fn uses_the_system_fonts_when_none_is_chosen() {
        let html = export("Hello", &ExportStyle::default());
        assert!(html.contains("font-family: -apple-system"));
        assert!(html.contains("font-family: ui-monospace"));
        assert!(html.contains("font-size: 12pt"));
    }

    #[test]
    fn font_names_cannot_break_out_of_the_stylesheet() {
        let style = ExportStyle {
            text_font: Some("Evil\"</style><script>".into()),
            ..ExportStyle::default()
        };
        let html = export("Hello", &style);
        assert!(!html.contains("</style><script>"));
        assert!(html.contains("\"Evil\\\"\\3C /style>"));
    }

    #[test]
    fn a_toc_lists_the_headings_as_nested_links() {
        let html = export(
            "[TOC]\n\n# Intro\n\n### Deep\n\n## Notes & <tips>\n\n# Intro\n",
            &ExportStyle::default(),
        );
        let start = html.find("<nav class=\"toc\">").expect("a contents block");
        let end = html[start..].find("</nav>").unwrap() + start;
        assert_eq!(
            &html[start..end],
            "<nav class=\"toc\">\n<p class=\"toc-title\">Contents</p>\n<ul>\n\
             <li><a href=\"#intro\">Intro</a>\n<ul>\n\
             <li><a href=\"#deep\">Deep</a></li>\n\
             <li><a href=\"#notes--tips\">Notes &amp; &lt;tips&gt;</a></li>\n\
             </ul>\n</li>\n\
             <li><a href=\"#intro-1\">Intro</a></li>\n</ul>\n"
        );
        assert!(html.contains("<h1 id=\"intro\">Intro</h1>"));
        assert!(html.contains("<h3 id=\"deep\">Deep</h3>"));
        assert!(html.contains("<h1 id=\"intro-1\">Intro</h1>"));
    }

    #[test]
    fn links_a_reference_to_its_note_whatever_the_case() {
        let html = export(
            "One[^Note], two[^b], again[^NOTE].\n\n[^b]: B.\n[^note]: N.\n",
            &ExportStyle::default(),
        );
        assert_eq!(html.matches("href=\"#Note\">1</a>").count(), 2);
        assert!(html.contains("href=\"#b\">2</a>"));
        assert!(html.contains("id=\"Note\"><sup class=\"footnote-definition-label\">1</sup>"));
        assert!(!html.contains("id=\"note\""));
    }

    #[test]
    fn a_toc_without_headings_leaves_nothing() {
        let html = export("[TOC]\n\nJust text.\n", &ExportStyle::default());
        assert!(!html.contains("<nav class=\"toc\">"));
        assert!(!html.contains("[TOC]"));
    }

    #[test]
    fn renders_the_markdown_the_preview_supports() {
        let markdown = "---\ntitle: x\n---\n\n# Title\n\n- [x] done\n- [ ] todo\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n\n~~gone~~ and a note[^1].\n\n[^1]: The note.\n";
        let html = export(markdown, &ExportStyle::default());
        assert!(html.contains("<table class=\"properties\">"));
        assert!(html.contains("<tr><th scope=\"row\">title</th><td>x</td></tr>"));
        assert!(html.contains("<h1 id=\"title\">Title</h1>"));
        assert!(html.contains("<span class=\"task done\">\u{2611}</span> done"));
        assert!(html.contains("<span class=\"task\">\u{2610}</span> todo"));
        assert!(html.contains("<td style=\"text-align: right\">2</td>"));
        assert!(html.contains("<del>gone</del>"));
        assert!(html.contains("class=\"footnote-definition\""));
    }

    #[test]
    fn renders_obsidian_syntax_like_the_preview() {
        let markdown = "---\ntitle: \"A <b>\"\npoem: |\n  one\n  two\n---\n\n> [!tip]- Read ==this==\n> Body with [[Weekly Review]].\n\n> [!WARNING]\n> Careful.\n\n==marked **bold**== and \\==not== and `==code==`\n";
        let html = export(markdown, &ExportStyle::default());
        assert!(html.contains("<tr><th scope=\"row\">title</th><td>A &lt;b&gt;</td></tr>"));
        assert!(html.contains("<td>one<br>two</td>"));
        assert!(html.contains(
            "<div class=\"callout tip\" data-callout=\"tip\">\n<p class=\"callout-title\">Read <mark>this</mark></p>\n<p>Body with <a href=\"Weekly%20Review.md\">Weekly Review</a>.</p>\n</div>"
        ));
        assert!(html.contains("<p class=\"callout-title\">Warning</p>\n<p>Careful.</p>"));
        assert!(html.contains(
            "<mark>marked </mark><strong><mark>bold</mark></strong> and ==not== and <code>==code==</code>"
        ));
        assert!(html.contains(".callout.tip {"));
        assert!(!html.contains("<blockquote>"));
        assert!(!html.contains("language-yaml"));
    }

    #[test]
    fn breaks_the_line_at_a_single_newline_like_the_preview() {
        let html = export("first\nsecond", &ExportStyle::default());
        assert!(html.contains("<p>first<br />\nsecond</p>"));
    }

    #[test]
    fn shows_html_as_source_like_the_preview() {
        let html = export(
            "<div onclick=\"x()\">hi</div>\n\nA <b>bold</b> tag.",
            &ExportStyle::default(),
        );
        assert!(
            html.contains("<pre class=\"html-source\">&lt;div onclick=\"x()\"&gt;hi&lt;/div&gt;")
        );
        assert!(html.contains("A <code>&lt;b&gt;</code>bold<code>&lt;/b&gt;</code> tag."));
        assert!(!html.contains("<div onclick"));
    }

    #[test]
    fn escapes_the_title() {
        let html = render_html(
            &ExportSource {
                markdown: "",
                title: "<b>&",
                base_dir: None,
            },
            &ExportStyle::default(),
        );
        assert!(html.contains("<title>&lt;b&gt;&amp;</title>"));
    }

    #[test]
    fn embeds_local_images_and_keeps_web_images() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("dot.png"), images::tests::png()).unwrap();
        let source = ExportSource {
            markdown: "![A *red* dot](dot.png \"Dot\")\n\n![web](https://example.com/a.png)\n\n![gone](gone.png)",
            title: "Images",
            base_dir: Some(dir.path()),
        };
        let html = render_html(&source, &ExportStyle::default());
        assert!(html.contains("<img src=\"data:image/png;base64,"));
        assert!(html.contains("alt=\"A red dot\" title=\"Dot\">"));
        assert!(html.contains("<img src=\"https://example.com/a.png\" alt=\"web\">"));
        assert!(html.contains("<img src=\"gone.png\" alt=\"gone\">"));
    }
}
