use crate::folder::{AttachmentKind, FileKind, file_kind};
use std::path::Path;

const FOLDER: &str = "file_icons/folder.svg";
const FOLDER_OPEN: &str = "file_icons/folder_open.svg";
const FOLDER_ASSETS: &str = "file_icons/folder_assets.svg";
const FOLDER_ASSETS_OPEN: &str = "file_icons/folder_assets_open.svg";
const FOLDER_IMAGES: &str = "file_icons/folder_images.svg";
const FOLDER_IMAGES_OPEN: &str = "file_icons/folder_images_open.svg";
const FOLDER_DOCS: &str = "file_icons/folder_docs.svg";
const FOLDER_DOCS_OPEN: &str = "file_icons/folder_docs_open.svg";
const FOLDER_ARCHIVE: &str = "file_icons/folder_archive.svg";
const FOLDER_ARCHIVE_OPEN: &str = "file_icons/folder_archive_open.svg";
const FOLDER_TEMPLATES: &str = "file_icons/folder_templates.svg";
const FOLDER_TEMPLATES_OPEN: &str = "file_icons/folder_templates_open.svg";

const MARKDOWN: &str = "file_icons/markdown.svg";
const README: &str = "file_icons/readme.svg";
const CHANGELOG: &str = "file_icons/changelog.svg";
const EXCALIDRAW: &str = "file_icons/excalidraw.svg";
const HTML: &str = "file_icons/html.svg";
const IMAGE: &str = "file_icons/image.svg";
const SVG: &str = "file_icons/svg.svg";
const PDF: &str = "file_icons/pdf.svg";
const AUDIO: &str = "file_icons/audio.svg";
const VIDEO: &str = "file_icons/video.svg";
const WORD: &str = "file_icons/word.svg";
const TABLE: &str = "file_icons/table.svg";
const POWERPOINT: &str = "file_icons/powerpoint.svg";
const FILE: &str = "file_icons/file.svg";

pub(crate) const ICONS: &[&str] = &[
    FOLDER,
    FOLDER_OPEN,
    FOLDER_ASSETS,
    FOLDER_ASSETS_OPEN,
    FOLDER_IMAGES,
    FOLDER_IMAGES_OPEN,
    FOLDER_DOCS,
    FOLDER_DOCS_OPEN,
    FOLDER_ARCHIVE,
    FOLDER_ARCHIVE_OPEN,
    FOLDER_TEMPLATES,
    FOLDER_TEMPLATES_OPEN,
    MARKDOWN,
    README,
    CHANGELOG,
    EXCALIDRAW,
    HTML,
    IMAGE,
    SVG,
    PDF,
    AUDIO,
    VIDEO,
    WORD,
    TABLE,
    POWERPOINT,
    FILE,
];

pub(crate) fn asset(path: &str) -> Option<&'static [u8]> {
    Some(match path {
        FOLDER => include_bytes!("../assets/file_icons/folder.svg"),
        FOLDER_OPEN => include_bytes!("../assets/file_icons/folder_open.svg"),
        FOLDER_ASSETS => include_bytes!("../assets/file_icons/folder_assets.svg"),
        FOLDER_ASSETS_OPEN => include_bytes!("../assets/file_icons/folder_assets_open.svg"),
        FOLDER_IMAGES => include_bytes!("../assets/file_icons/folder_images.svg"),
        FOLDER_IMAGES_OPEN => include_bytes!("../assets/file_icons/folder_images_open.svg"),
        FOLDER_DOCS => include_bytes!("../assets/file_icons/folder_docs.svg"),
        FOLDER_DOCS_OPEN => include_bytes!("../assets/file_icons/folder_docs_open.svg"),
        FOLDER_ARCHIVE => include_bytes!("../assets/file_icons/folder_archive.svg"),
        FOLDER_ARCHIVE_OPEN => include_bytes!("../assets/file_icons/folder_archive_open.svg"),
        FOLDER_TEMPLATES => include_bytes!("../assets/file_icons/folder_templates.svg"),
        FOLDER_TEMPLATES_OPEN => include_bytes!("../assets/file_icons/folder_templates_open.svg"),
        MARKDOWN => include_bytes!("../assets/file_icons/markdown.svg"),
        README => include_bytes!("../assets/file_icons/readme.svg"),
        CHANGELOG => include_bytes!("../assets/file_icons/changelog.svg"),
        EXCALIDRAW => include_bytes!("../assets/file_icons/excalidraw.svg"),
        HTML => include_bytes!("../assets/file_icons/html.svg"),
        IMAGE => include_bytes!("../assets/file_icons/image.svg"),
        SVG => include_bytes!("../assets/file_icons/svg.svg"),
        PDF => include_bytes!("../assets/file_icons/pdf.svg"),
        AUDIO => include_bytes!("../assets/file_icons/audio.svg"),
        VIDEO => include_bytes!("../assets/file_icons/video.svg"),
        WORD => include_bytes!("../assets/file_icons/word.svg"),
        TABLE => include_bytes!("../assets/file_icons/table.svg"),
        POWERPOINT => include_bytes!("../assets/file_icons/powerpoint.svg"),
        FILE => include_bytes!("../assets/file_icons/file.svg"),
        _ => return None,
    })
}

pub(crate) fn for_folder(path: &Path, open: bool) -> &'static str {
    let name = path.file_name().and_then(|name| name.to_str());
    let matches = |names: &[&str]| {
        name.is_some_and(|name| {
            names
                .iter()
                .any(|candidate| name.eq_ignore_ascii_case(candidate))
        })
    };
    let (closed, expanded) = if matches(&["assets", "attachments", "resources", "static"]) {
        (FOLDER_ASSETS, FOLDER_ASSETS_OPEN)
    } else if matches(&["images", "img", "photos", "pictures", "media"]) {
        (FOLDER_IMAGES, FOLDER_IMAGES_OPEN)
    } else if matches(&["docs", "doc", "notes", "guides"]) {
        (FOLDER_DOCS, FOLDER_DOCS_OPEN)
    } else if matches(&["archive", "archives", "backup", "old"]) {
        (FOLDER_ARCHIVE, FOLDER_ARCHIVE_OPEN)
    } else if matches(&["templates", "template"]) {
        (FOLDER_TEMPLATES, FOLDER_TEMPLATES_OPEN)
    } else {
        (FOLDER, FOLDER_OPEN)
    };
    if open { expanded } else { closed }
}

pub(crate) fn for_path(path: &Path) -> &'static str {
    if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
        if name.eq_ignore_ascii_case("readme.md")
            || name.eq_ignore_ascii_case("readme.markdown")
            || name.eq_ignore_ascii_case("readme")
        {
            return README;
        }
        if name.eq_ignore_ascii_case("changelog.md")
            || name.eq_ignore_ascii_case("changelog.markdown")
            || name.eq_ignore_ascii_case("changelog")
        {
            return CHANGELOG;
        }
    }
    let ext = path.extension().and_then(|ext| ext.to_str());
    match file_kind(path) {
        Some(FileKind::Markdown) => MARKDOWN,
        Some(FileKind::Board) => EXCALIDRAW,
        Some(FileKind::Html) => HTML,
        Some(FileKind::Image) => {
            if ext.is_some_and(|ext| ext.eq_ignore_ascii_case("svg")) {
                SVG
            } else {
                IMAGE
            }
        }
        Some(FileKind::Attachment(AttachmentKind::Image)) => IMAGE,
        Some(FileKind::Attachment(AttachmentKind::Pdf)) => PDF,
        Some(FileKind::Attachment(AttachmentKind::Media)) => match ext {
            Some(ext)
                if ["mp4", "mov", "m4v", "webm"]
                    .iter()
                    .any(|video| ext.eq_ignore_ascii_case(video)) =>
            {
                VIDEO
            }
            _ => AUDIO,
        },
        Some(FileKind::Attachment(AttachmentKind::Document)) => match ext {
            Some(ext)
                if ["doc", "docx", "pages"]
                    .iter()
                    .any(|word| ext.eq_ignore_ascii_case(word)) =>
            {
                WORD
            }
            Some(ext)
                if ["xls", "xlsx", "numbers", "csv"]
                    .iter()
                    .any(|table| ext.eq_ignore_ascii_case(table)) =>
            {
                TABLE
            }
            Some(ext)
                if ["ppt", "pptx", "key"]
                    .iter()
                    .any(|slides| ext.eq_ignore_ascii_case(slides)) =>
            {
                POWERPOINT
            }
            _ => FILE,
        },
        None => FILE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_registered_icon_loads_svg_bytes() {
        for icon in ICONS {
            let bytes = asset(icon).expect(icon);
            assert!(bytes.starts_with(b"<svg"), "{icon} should start with <svg");
        }
        assert!(asset("file_icons/missing.svg").is_none());
    }

    #[test]
    fn folder_icons_match_semantic_names_and_open_states() {
        assert_eq!(for_folder(Path::new("vault/Assets"), false), FOLDER_ASSETS);
        assert_eq!(
            for_folder(Path::new("vault/assets"), true),
            FOLDER_ASSETS_OPEN
        );
        assert_eq!(for_folder(Path::new("vault/images"), false), FOLDER_IMAGES);
        assert_eq!(for_folder(Path::new("vault/docs"), true), FOLDER_DOCS_OPEN);
        assert_eq!(
            for_folder(Path::new("vault/Archive"), false),
            FOLDER_ARCHIVE
        );
        assert_eq!(
            for_folder(Path::new("vault/Templates"), true),
            FOLDER_TEMPLATES_OPEN
        );
        assert_eq!(for_folder(Path::new("vault/Journal"), false), FOLDER);
        assert_eq!(for_folder(Path::new("vault/Journal"), true), FOLDER_OPEN);
        assert_eq!(for_folder(Path::new(""), false), FOLDER);
        assert_eq!(for_folder(Path::new("/"), true), FOLDER_OPEN);
    }

    #[test]
    fn file_icons_distinguish_supported_formats_and_special_notes() {
        assert_eq!(for_path(Path::new("README.md")), README);
        assert_eq!(for_path(Path::new("README")), README);
        assert_eq!(for_path(Path::new("docs/CHANGELOG.MD")), CHANGELOG);
        assert_eq!(for_path(Path::new("docs/Welcome.md")), MARKDOWN);
        assert_eq!(for_path(Path::new("System.excalidraw")), EXCALIDRAW);
        assert_eq!(for_path(Path::new("assets/cover.png")), IMAGE);
        assert_eq!(for_path(Path::new("assets/photo.HEIC")), IMAGE);
        assert_eq!(for_path(Path::new("assets/logo.svg")), SVG);
        assert_eq!(for_path(Path::new("spec.pdf")), PDF);
        assert_eq!(for_path(Path::new("notes.mp3")), AUDIO);
        assert_eq!(for_path(Path::new("demo.MP4")), VIDEO);
        assert_eq!(for_path(Path::new("brief.docx")), WORD);
        assert_eq!(for_path(Path::new("metrics.xlsx")), TABLE);
        assert_eq!(for_path(Path::new("data.csv")), TABLE);
        assert_eq!(for_path(Path::new("deck.pptx")), POWERPOINT);
        assert_eq!(for_path(Path::new("unknown.bin")), FILE);
    }
}
