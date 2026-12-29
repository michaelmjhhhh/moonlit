mod diagrams;
mod docx;
mod html;
mod images;
#[cfg(target_os = "macos")]
pub mod pdf;

use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

pub use diagrams::ExportWarnings;
use diagrams::Items;
pub use docx::render_docx;
pub use html::render_html;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Html,
    Pdf,
    Docx,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Pdf => "pdf",
            Self::Docx => "docx",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportStyle {
    pub text_font: Option<String>,
    pub text_size_px: f32,
    pub code_font: Option<String>,
    pub paper: (f32, f32),
    pub mermaid_theme: mermaid::MermaidTheme,
}

impl Default for ExportStyle {
    fn default() -> Self {
        Self {
            text_font: None,
            text_size_px: 16.,
            code_font: None,
            paper: A4,
            mermaid_theme: mermaid::MermaidTheme::default(),
        }
    }
}

pub const A4: (f32, f32) = (595.28, 841.89);

pub(crate) const MARGIN_PT: f32 = 72.;
const CSS_PX_TO_PT: f32 = 72. / 96.;

impl ExportStyle {
    pub(crate) fn text_size_pt(&self) -> f32 {
        self.text_size_px * CSS_PX_TO_PT
    }

    pub(crate) fn content_width_pt(&self) -> f32 {
        (self.paper.0 - 2. * MARGIN_PT).max(72.)
    }

    pub(crate) fn diagram_height_px(&self) -> f32 {
        ((self.paper.1 - 2. * MARGIN_PT) / CSS_PX_TO_PT - 2. * self.text_size_px).max(1.)
    }
}

#[derive(Clone, Copy)]
pub struct ExportSource<'a> {
    pub markdown: &'a str,
    pub title: &'a str,
    pub base_dir: Option<&'a Path>,
}

#[derive(Clone, Copy)]
pub enum Document<'a> {
    Markdown(ExportSource<'a>),
    Drawing {
        drawing: &'a board::Drawing,
        title: &'a str,
    },
}

impl<'a> From<&ExportSource<'a>> for Document<'a> {
    fn from(source: &ExportSource<'a>) -> Self {
        Self::Markdown(*source)
    }
}

pub struct Destination {
    path: PathBuf,
    allow_replace: bool,
}

impl Destination {
    pub fn selected(mut path: PathBuf, extension: &str) -> Self {
        let allow_replace = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(extension));
        if !allow_replace {
            path.as_mut_os_string().push(format!(".{extension}"));
        }
        Self {
            path,
            allow_replace,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn write(&self, bytes: &[u8]) -> Result<()> {
        self.stage(|temp| {
            temp.write_all(bytes)?;
            Ok(())
        })
    }

    // EXTERNAL(macos): The save dialog confirms replacement only for the exact filename the user chose.
    fn stage(&self, write: impl FnOnce(&mut tempfile::NamedTempFile) -> Result<()>) -> Result<()> {
        let dir = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temp = tempfile::NamedTempFile::new_in(dir)
            .with_context(|| format!("couldn’t write to {}", dir.display()))?;
        write(&mut temp)?;
        std::fs::File::open(temp.path())?.sync_all()?;
        if self.allow_replace {
            temp.persist(&self.path)
                .with_context(|| format!("couldn’t write {}", self.path.display()))?;
        } else {
            temp.persist_noclobber(&self.path).with_context(|| format!(
                "Couldn’t create {}. Choose an unused name or select the existing file to replace it.",
                self.path.display()
            ))?;
        }
        Ok(())
    }
}

pub fn export_document(
    format: ExportFormat,
    document: Document<'_>,
    style: &ExportStyle,
    destination: &Destination,
) -> Result<ExportWarnings> {
    let items = Items::new(document, style, format)?;
    match format {
        ExportFormat::Html => {
            let (page, warnings) = html::render(items);
            destination.write(page.as_bytes())?;
            Ok(warnings)
        }
        ExportFormat::Docx => {
            let (bytes, warnings) = docx::render(items)?;
            destination.write(&bytes)?;
            Ok(warnings)
        }
        #[cfg(target_os = "macos")]
        ExportFormat::Pdf => pdf::print(items, destination, &pdf::current_executable()?),
        #[cfg(not(target_os = "macos"))]
        ExportFormat::Pdf => anyhow::bail!("PDF export is only available on macOS"),
    }
}

pub fn export(
    format: ExportFormat,
    source: &ExportSource,
    style: &ExportStyle,
    path: &Path,
) -> Result<()> {
    let destination = Destination {
        path: path.to_owned(),
        allow_replace: true,
    };
    export_document(format, source.into(), style, &destination)?;
    Ok(())
}

pub fn write_atomically(path: &Path, bytes: &[u8]) -> Result<()> {
    Destination {
        path: path.to_owned(),
        allow_replace: true,
    }
    .write(bytes)
}

pub(crate) const ACCENT: u32 = 0xEB4B10;
pub(crate) const HIGHLIGHT_OPACITY: f32 = 0.18;
pub(crate) const CALLOUT_OPACITY: f32 = 0.1;
pub(crate) const CALLOUT_HIGHLIGHT_OPACITY: f32 = 0.28;

pub(crate) fn tone_color(tone: markdown::CalloutTone) -> u32 {
    use markdown::CalloutTone;
    match tone {
        CalloutTone::Note => 0x1F6FD1,
        CalloutTone::Tip | CalloutTone::Success => 0x1F8A5B,
        CalloutTone::Question | CalloutTone::Warning => 0xB7791F,
        CalloutTone::Danger => 0xD93036,
        CalloutTone::Quote => 0x5C5F68,
    }
}

pub(crate) fn tint(color: u32, opacity: f32) -> u32 {
    let channel = |shift: u32| {
        let value = ((color >> shift) & 0xFF) as f32;
        (255. - (255. - value) * opacity).round() as u32
    };
    channel(16) << 16 | channel(8) << 8 | channel(0)
}

pub(crate) fn hex(color: u32) -> String {
    format!("{color:06X}")
}

// EXTERNAL(xml): XML 1.0 forbids control characters outside \t, \n, \r and U+FFFE/U+FFFF; Word rejects them.
pub(crate) fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r') || (c >= ' ' && !matches!(c, '\u{FFFE}' | '\u{FFFF}'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appended_drawing_extension_never_overwrites_an_existing_export() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("board.svg");
        let destination = Destination::selected(dir.path().join("board"), "svg");
        destination.write(b"first").unwrap();
        assert!(destination.write(b"second").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        Destination::selected(path.clone(), "svg")
            .write(b"confirmed")
            .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"confirmed");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn writes_atomically_and_replaces_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.html");
        write_atomically(&path, b"first").unwrap();
        write_atomically(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(leftovers, vec![std::ffi::OsString::from("out.html")]);
    }

    #[test]
    fn a_failed_write_leaves_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing").join("out.html");
        assert!(write_atomically(&path, b"x").is_err());
        assert!(!path.exists());
    }

    #[test]
    fn tints_colors_as_washes_on_white() {
        assert_eq!(hex(tint(0x000000, 0.5)), "808080");
        assert_eq!(hex(tint(ACCENT, 1.)), "EB4B10");
        assert_eq!(hex(tint(ACCENT, 0.)), "FFFFFF");
    }

    #[test]
    fn rejects_characters_xml_cannot_hold() {
        assert!(is_xml_char('a'));
        assert!(is_xml_char('\n'));
        assert!(is_xml_char('中'));
        assert!(!is_xml_char('\u{0B}'));
        assert!(!is_xml_char('\u{FFFF}'));
    }
}
