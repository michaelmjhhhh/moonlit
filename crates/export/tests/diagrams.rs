use std::fs;
use std::io::{Cursor, Read as _};
use std::path::Path;

use base64::Engine as _;
use board::{Drawing, Shape};
use export::{Destination, Document, ExportFormat, ExportSource, ExportStyle, export_document};
use zip::ZipArchive;

const FLOW: &str = r#"~~~MeRMaID {#flow}
flowchart LR
    accTitle: Review & ship
    accDescr {
        Check the request
        before sending
    }
    A[开始] --> B[Done]
~~~"#;

fn source<'a>(markdown: &'a str, dir: &'a Path) -> ExportSource<'a> {
    ExportSource {
        markdown,
        title: "Draft & review",
        base_dir: Some(dir),
    }
}

fn drawing() -> Drawing {
    let mut drawing = Drawing::parse(board::EMPTY).unwrap();
    drawing.draw(Shape::Rect, &[[-80., -30.], [160., 65.]]);
    drawing.label(None, [-45., 0.], "输入 / Start".into());
    let mut png = Cursor::new(Vec::new());
    image::RgbImage::from_pixel(16, 16, image::Rgb([15, 70, 210]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    drawing.picture(board::Picture::decode(png.get_ref()).unwrap(), [125., 30.]);
    drawing
}

fn svgs(html: &str) -> Vec<String> {
    html.split("data:image/svg+xml;base64,")
        .skip(1)
        .map(|part| {
            let encoded = part.split_once('"').unwrap().0;
            let data = base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .unwrap();
            String::from_utf8(data).unwrap()
        })
        .collect()
}

fn part(zip: &mut ZipArchive<Cursor<Vec<u8>>>, name: &str) -> Vec<u8> {
    let mut data = Vec::new();
    zip.by_name(name).unwrap().read_to_end(&mut data).unwrap();
    data
}

#[test]
fn html_embeds_portable_vectors_with_accessible_labels_and_local_assets() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("草图 one.Excalidraw");
    fs::write(&path, drawing().serialize().unwrap()).unwrap();
    let markdown = format!(
        "{FLOW}\n\n![图 & draft|142](%E8%8D%89%E5%9B%BE%20one.Excalidraw?v=2#detail \"A & B\")\n\n![](<file://{}>)",
        path.display()
    );
    let html = export::render_html(&source(&markdown, dir.path()), &ExportStyle::default());
    assert!(html.contains("alt=\"Check the request before sending\""));
    assert!(html.contains("title=\"Review &amp; ship\""));
    assert!(html.contains("alt=\"图 &amp; draft\""));
    assert!(html.contains("width=\"142\" title=\"A &amp; B\""));
    assert!(html.contains("alt=\"草图 one\""));
    assert!(!html.contains("flowchart LR"));
    assert!(!html.contains(".Excalidraw"));
    assert!(!html.contains("<script"));
    let images = svgs(&html);
    assert_eq!(images.len(), 3);
    assert_eq!(images[1], images[2]);
    for svg in &images {
        let doc = roxmltree::Document::parse(svg).unwrap();
        assert!(doc.root_element().attribute("viewBox").is_some());
        assert!(doc.descendants().any(|node| node.has_tag_name("path")));
        assert!(!svg.contains("<text"));
        assert!(!svg.contains("<script"));
        assert!(!svg.contains("file:"));
    }
    assert!(images[1].contains("data:image/png;base64,"));
}

#[test]
fn word_embeds_sharp_images_with_unique_ids_and_proportional_inline_sizes() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("board.excalidraw"),
        drawing().serialize().unwrap(),
    )
    .unwrap();
    let md = format!(
        "{FLOW}\n\n[![A & \"B\"|480](board.excalidraw)](https://example.invalid)\n\n| title | drawing |\n| --- | --- |\n| row | ![小图\\|90](board.excalidraw) |\n"
    );
    let bytes = export::render_docx(&source(&md, dir.path()), &ExportStyle::default()).unwrap();
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let xml = String::from_utf8(part(&mut zip, "word/document.xml")).unwrap();
    let rels = String::from_utf8(part(&mut zip, "word/_rels/document.xml.rels")).unwrap();
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let rels = roxmltree::Document::parse(&rels).unwrap();
    assert!(!xml.contains("flowchart LR"));
    assert!(!xml.contains("board.excalidraw"));
    let pictures: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("inline"))
        .collect();
    assert_eq!(pictures.len(), 3);
    for (i, label) in ["Check the request before sending", "A & \"B\"", "小图"]
        .iter()
        .enumerate()
    {
        let element = |tag: &str| {
            pictures[i]
                .descendants()
                .find(|n| n.has_tag_name(tag))
                .unwrap()
        };
        let props = element("docPr");
        assert_eq!(props.attribute("id").unwrap(), (i + 1).to_string());
        assert_eq!(props.attribute("descr"), Some(*label));
        let id = element("blip")
            .attributes()
            .find(|a| a.name() == "embed")
            .unwrap()
            .value();
        let rel = rels
            .descendants()
            .find(|n| n.attribute("Id") == Some(id))
            .unwrap();
        assert!(rel.attribute("TargetMode").is_none());
        let target = format!("word/{}", rel.attribute("Target").unwrap());
        let png = part(&mut zip, &target);
        assert_eq!(image::guess_format(&png).unwrap(), image::ImageFormat::Png);
        let image = image::load_from_memory(&png).unwrap().to_rgb8();
        let px = |attr| {
            element("extent")
                .attribute(attr)
                .unwrap()
                .parse::<f32>()
                .unwrap()
                / 9525.
        };
        let (w, h) = (px("cx"), px("cy"));
        assert!(image.width() as f32 >= 2.9 * w);
        assert!((image.width() as f32 / image.height() as f32 - w / h).abs() < 0.03);
        assert!(image.pixels().any(|p| p[0] < 100 && p[2] > 160));
        if i != 0 {
            assert_eq!(w, if i == 1 { 480. } else { 90. });
            assert!((image.width() as f32 - 3. * w).abs() <= 1.);
        }
    }
}

#[test]
fn standalone_exports_use_the_current_drawing_and_constrain_both_axes() {
    let dir = tempfile::tempdir().unwrap();
    let mut drawing = drawing();
    let saved = drawing.serialize().unwrap();
    drawing.draw(Shape::Line, &[[-30., 120.], [0., 7200.]]);
    let doc = Document::Drawing {
        drawing: &drawing,
        title: "Draft <2>",
    };
    let style = ExportStyle {
        paper: (792., 612.),
        ..Default::default()
    };
    let destination = Destination::selected(dir.path().join("draft.v2"), "html");
    let warnings = export_document(ExportFormat::Html, doc, &style, &destination).unwrap();
    assert!(warnings.message().is_none());
    let html = fs::read_to_string(dir.path().join("draft.v2.html")).unwrap();
    assert!(html.contains("<title>Draft &lt;2&gt;</title>"));
    assert!(html.contains("alt=\"Draft &lt;2&gt;\""));
    assert!(!html.contains(&saved));
    let images = svgs(&html);
    assert_eq!(images.len(), 1);
    let tree = resvg::usvg::Tree::from_str(&images[0], &Default::default()).unwrap();
    assert!(tree.size().height() > 7200.);
    let destination = Destination::selected(dir.path().join("draft.DOCX"), "docx");
    export_document(ExportFormat::Docx, doc, &style, &destination).unwrap();
    let mut zip = ZipArchive::new(Cursor::new(
        fs::read(dir.path().join("draft.DOCX")).unwrap(),
    ))
    .unwrap();
    let xml = String::from_utf8(part(&mut zip, "word/document.xml")).unwrap();
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let extent = doc
        .descendants()
        .find(|n| n.has_tag_name("extent"))
        .unwrap();
    let height = extent.attribute("cy").unwrap().parse::<f32>().unwrap() / 9525.;
    assert!(height > 500. && height < (style.paper.1 - 144.) / 0.75);
    let media = zip
        .file_names()
        .find(|n| n.ends_with(".png"))
        .unwrap()
        .to_owned();
    let image = image::load_from_memory(&part(&mut zip, &media)).unwrap();
    assert_eq!(image.height(), 4096);
}

#[test]
fn invalid_embeds_leave_readable_fallbacks_and_preserve_the_rest_of_the_note() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("empty.excalidraw"), board::EMPTY).unwrap();
    fs::write(dir.path().join("bad.excalidraw"), "not JSON").unwrap();
    let md = format!(
        "~~~mermaid\nunknownDiagram\n<script>bad()</script>\n~~~\n\n![Deleted](empty.excalidraw) ![Missing|80](missing.excalidraw) ![Broken](bad.excalidraw) ![Remote](https://example.invalid/file.excalidraw)\n\n~~~mermaid\nflowchart TD\n~~~\n\n~~~mermaid-extra\ngraph LR\n~~~\n\n{FLOW}\n\nAfter"
    );
    for format in [ExportFormat::Html, ExportFormat::Docx] {
        let dest = Destination::selected(dir.path().join("out"), format.extension());
        let warnings = export_document(
            format,
            (&source(&md, dir.path())).into(),
            &Default::default(),
            &dest,
        )
        .unwrap();
        let message = warnings.message().unwrap();
        assert!(message.contains("Mermaid") && message.contains("drawings"));
        let data = fs::read(dest.path()).unwrap();
        let text = if format == ExportFormat::Html {
            let html = String::from_utf8(data).unwrap();
            assert_eq!(svgs(&html).len(), 1);
            html
        } else {
            let mut zip = ZipArchive::new(Cursor::new(data)).unwrap();
            let xml = String::from_utf8(part(&mut zip, "word/document.xml")).unwrap();
            assert_eq!(xml.matches("<wp:docPr ").count(), 1);
            xml
        };
        for alt in ["Deleted", "Missing", "Broken", "Remote"] {
            assert!(text.contains(&format!("Drawing unavailable ({alt})")));
        }
        assert!(
            text.contains("unknownDiagram")
                && text.contains("flowchart TD")
                && text.contains("graph LR")
                && text.contains("After")
        );
        assert!(!text.contains("<script>") && !text.contains("example.invalid"));
    }
}

#[test]
fn a_failed_standalone_render_keeps_previous_exports_intact() {
    let dir = tempfile::tempdir().unwrap();
    let mut deleted = Drawing::parse(board::EMPTY).unwrap();
    let id = deleted.draw(Shape::Rect, &[[0., 0.], [100., 140.]]);
    let mut hidden = deleted.clone();
    hidden.style(&[id.clone()].into(), &board::Property::Opacity(0.));
    deleted.delete([id].into_iter().collect());
    let serialized = drawing().serialize().unwrap();
    let damaged =
        Drawing::parse(&serialized.replace("data:image/png;base64,", "missing:")).unwrap();
    let data = serialized
        .split_once("data:image/png;base64,")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap();
    let truncated = Drawing::parse(&serialized.replace(data, &data[..44])).unwrap();
    for drawing in [&deleted, &hidden, &damaged, &truncated] {
        let doc = Document::Drawing {
            drawing,
            title: "Invalid",
        };
        for format in [ExportFormat::Html, ExportFormat::Pdf, ExportFormat::Docx] {
            let path = dir.path().join(format!("previous.{}", format.extension()));
            fs::write(&path, b"previous").unwrap();
            let dest = Destination::selected(path.clone(), format.extension());
            assert!(export_document(format, doc, &Default::default(), &dest).is_err());
            assert_eq!(fs::read(path).unwrap(), b"previous");
        }
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
}

#[test]
fn drawing_exports_fit_the_painted_text_and_rotated_strokes() {
    let dir = tempfile::tempdir().unwrap();
    for element in [
        r#"{"id":"t","type":"text","x":40,"y":80,"width":50,"height":20,"fontFamily":5,"fontSize":22,"textAlign":"center","text":"Excalidraw label"}"#,
        r#"{"id":"r","type":"rectangle","x":40,"y":80,"width":160,"height":100,"angle":0.87,"strokeWidth":45}"#,
    ] {
        let drawing = Drawing::parse(&board::EMPTY.replace("[]", &format!("[{element}]"))).unwrap();
        let document = Document::Drawing {
            drawing: &drawing,
            title: "Bounds",
        };
        let dest = Destination::selected(dir.path().join("fit.docx"), "docx");
        export_document(ExportFormat::Docx, document, &Default::default(), &dest).unwrap();
        let mut archive = ZipArchive::new(Cursor::new(fs::read(dest.path()).unwrap())).unwrap();
        let media = archive
            .file_names()
            .find(|n| n.ends_with(".png"))
            .unwrap()
            .to_owned();
        let image = image::load_from_memory(&part(&mut archive, &media))
            .unwrap()
            .to_rgb8();
        let mut ink = 0;
        for (x, y, pixel) in image.enumerate_pixels() {
            if pixel[0] < 200 {
                assert!(
                    x > 0 && y > 0 && x + 1 < image.width() && y + 1 < image.height(),
                    "{element} touches the edge at ({x}, {y})"
                );
                ink += 1;
            }
        }
        assert!(ink > 100);
    }
}

fn scene_with_image(extra: &str, image_props: &str, data: &str) -> Drawing {
    let json = format!(
        r#"{{
        "type":"excalidraw","version":2,
        "elements":[{extra}{{"id":"picture","type":"image","fileId":"asset","x":65000,"y":20,"width":120,"height":100{image_props}}}],
        "files":{{"asset":{{"id":"asset","mimeType":"image/png","dataURL":"{data}"}}}}
    }}"#
    );
    Drawing::parse(&json).unwrap()
}

#[test]
fn invisible_elements_and_their_assets_are_excluded_before_sizing() {
    let rect = r#"{"type":"rectangle","id":"box","x":10,"y":10,"width":100,"height":80},"#;
    let frame =
        r#"{"id":"frame","type":"frame","x":64000,"y":0,"width":1500,"height":500,"opacity":0},"#;
    let image = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(solid_png(255))
    );
    for drawing in [
        scene_with_image(rect, r#","opacity":0"#, &image),
        scene_with_image(rect, r#","opacity":0"#, ""),
        scene_with_image(&format!("{rect}{frame}"), r#","frameId":"frame""#, &image),
        scene_with_image(
            rect,
            "",
            &format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(solid_png(0))
            ),
        ),
    ] {
        let tree = drawing.export_tree().unwrap();
        assert_eq!(tree.size().width(), 124.);
        assert!(!tree.to_string(&Default::default()).contains("data:image/"));
    }
}

fn solid_png(alpha: u8) -> Vec<u8> {
    let mut png = Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(8, 8, image::Rgba([22, 80, 210, alpha]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    png.into_inner()
}

#[test]
fn empty_image_only_scenes_do_not_replace_previous_exports() {
    let dir = tempfile::tempdir().unwrap();
    let base64 = base64::engine::general_purpose::STANDARD;
    for data in [
        format!("data:image/png;base64,{}", base64.encode(solid_png(0))),
        format!(
            "data:image/svg+xml;base64,{}",
            base64.encode(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"/>"#)
        ),
        format!(
            "data:image/svg+xml;base64,{}",
            base64.encode(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><g opacity="0"><rect width="18" height="18"/></g></svg>"#)
        ),
    ] {
        let drawing = scene_with_image("", "", &data);
        for format in [ExportFormat::Html, ExportFormat::Docx, ExportFormat::Pdf] {
            let dest = Destination::selected(
                dir.path().join(format!("previous.{}", format.extension())),
                format.extension(),
            );
            fs::write(dest.path(), b"previous").unwrap();
            let document = Document::Drawing {
                drawing: &drawing,
                title: "Blank",
            };
            assert!(export_document(format, document, &Default::default(), &dest).is_err());
            assert_eq!(fs::read(dest.path()).unwrap(), b"previous");
        }
    }
}

#[test]
fn the_picture_payload_determines_its_format_even_with_a_wrong_mime_type() {
    let dir = tempfile::tempdir().unwrap();
    let serialized = drawing()
        .serialize()
        .unwrap()
        .replace("image/png", "image/jpeg");
    fs::write(dir.path().join("board.excalidraw"), serialized).unwrap();
    let note = source("![](board.excalidraw)", dir.path());
    let html = export::render_html(&note, &Default::default());
    assert!(svgs(&html)[0].contains("data:image/png;base64,"));
}

#[test]
fn read_only_drawings_keep_supported_content_and_warn_for_both_export_paths() {
    let dir = tempfile::tempdir().unwrap();
    let raw = r#"{"type":"excalidraw","version":99,"elements":[
        {"type":"rectangle","id":"box","x":20,"y":10,"width":120,"height":80}
    ]}"#;
    let drawing = Drawing::parse(raw).unwrap();
    assert!(drawing.readonly());
    fs::write(dir.path().join("future.excalidraw"), raw).unwrap();
    let note = source("![Future](future.excalidraw)", dir.path());
    for (name, doc) in [
        (
            "board",
            Document::Drawing {
                drawing: &drawing,
                title: "Future",
            },
        ),
        ("note", Document::Markdown(note)),
    ] {
        let dest = Destination::selected(dir.path().join(name), "html");
        let warnings =
            export_document(ExportFormat::Html, doc, &Default::default(), &dest).unwrap();
        assert!(warnings.message().unwrap().contains("Read-only"));
        assert_eq!(svgs(&fs::read_to_string(dest.path()).unwrap()).len(), 1);
    }
    assert_eq!(
        fs::read_to_string(dir.path().join("future.excalidraw")).unwrap(),
        raw
    );
}

#[test]
fn only_standalone_diagrams_stay_with_their_heading_on_print() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("board.excalidraw"),
        drawing().serialize().unwrap(),
    )
    .unwrap();
    let md = format!(
        "# First\n\n{FLOW}\n\n## Second\n\n![Solo](board.excalidraw)\n\n## Third\n\n![Inline](board.excalidraw) in a sentence.\n\n### Last\n\nDone."
    );
    let html = export::render_html(&source(&md, dir.path()), &Default::default());
    assert_eq!(html.matches("<div class=\"diagram-section\">").count(), 2);
    assert_eq!(html.matches("</div>").count(), 2);
    assert_eq!(svgs(&html).len(), 3);
    assert!(html.contains("> in a sentence.</p>"));
    assert!(html.contains(">Last</h3>") && html.contains("<p>Done.</p>"));
}
