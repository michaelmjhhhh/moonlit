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

fn split_png(right: [u8; 4]) -> String {
    let mut data = Cursor::new(Vec::new());
    image::RgbaImage::from_fn(8, 4, |x, _| {
        image::Rgba(if x < 4 { [255, 0, 0, 255] } else { right })
    })
    .write_to(&mut data, image::ImageFormat::Png)
    .unwrap();
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(data.into_inner())
    )
}

fn embedded_pngs(svg: &str) -> Vec<image::RgbaImage> {
    svg.split("data:image/png;base64,")
        .skip(1)
        .map(|url| {
            let data = base64::engine::general_purpose::STANDARD
                .decode(url.split_once('"').unwrap().0.trim())
                .unwrap();
            image::load_from_memory(&data).unwrap().into_rgba8()
        })
        .collect()
}

const RIGHT_HALF: &str =
    r#","crop":{"x":8,"y":0,"width":8,"height":8,"naturalWidth":16,"naturalHeight":8}"#;

#[test]
fn image_crops_exclude_hidden_pixels_and_do_not_change_the_original_drawing() {
    let data = split_png([0, 0, 255, 255]);
    let board = scene_with_image("", RIGHT_HALF, &data);
    let original = board.serialize().unwrap();
    let tree = board.export_tree().unwrap();
    let images = embedded_pngs(&tree.to_string(&Default::default()));
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].dimensions(), (4, 4));
    assert!(images[0].pixels().all(|p| p.0 == [0, 0, 255, 255]));
    assert_eq!(board.serialize().unwrap(), original);
    assert!(original.contains(&data));
}

#[test]
fn transparent_paint_and_clipped_children_do_not_expand_the_drawing() {
    for extra in [
        r#"{"id":"hidden","type":"rectangle","strokeColor":"transparent","backgroundColor":"transparent","x":65000,"y":0,"width":500,"height":500}"#,
        r#"{"id":"outside","type":"rectangle","frameId":"frame","x":65000,"y":0,"width":300,"height":30}"#,
        r#"{"id":"overlap","type":"rectangle","frameId":"frame","x":80,"y":10,"width":65000,"height":30}"#,
    ] {
        let elements = format!(
            r#"[{{"id":"frame","type":"frame","x":0,"y":0,"width":160,"height":120}},{extra}]"#
        );
        let drawing = Drawing::parse(&board::EMPTY.replace("[]", &elements)).unwrap();
        let size = drawing.export_tree().unwrap().size();
        assert!(
            size.width() < 300. && size.height() < 250.,
            "{extra}: {size:?}"
        );
    }
}

#[test]
fn identical_image_placements_share_bytes_and_similar_file_ids_stay_distinct() {
    let dir = tempfile::tempdir().unwrap();
    let red = split_png([255, 0, 0, 255]);
    let blue = split_png([0, 0, 255, 255]);
    let note = source("![](assets.excalidraw)", dir.path());
    let board = format!(
        r#"{{"type":"excalidraw","version":2,"elements":[
            {{"id":"a","type":"image","fileId":"img.a","x":0,"y":0,"width":80,"height":40}},
            {{"id":"b","type":"image","fileId":"img_a","x":100,"y":0,"width":80,"height":40}},
            {{"id":"c","type":"image","fileId":"img.a","x":200,"y":0,"width":160,"height":80}}
        ],"files":{{
            "img.a":{{"id":"img.a","mimeType":"image/png","dataURL":"{red}"}},
            "img_a":{{"id":"img_a","mimeType":"image/png","dataURL":"{blue}"}}
        }}}}"#
    );
    fs::write(dir.path().join("assets.excalidraw"), board).unwrap();
    let svg = svgs(&export::render_html(&note, &Default::default())).remove(0);
    let images = embedded_pngs(&svg);
    assert_eq!(images.len(), 2);
    assert_ne!(images[0], images[1]);
    let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).unwrap();
    let mut pixels = resvg::tiny_skia::Pixmap::new(384, 104).unwrap();
    resvg::render(&tree, Default::default(), &mut pixels.as_mut());
    assert_eq!(pixels.pixel(32, 25).unwrap().red(), 255);
    assert_eq!(pixels.pixel(176, 25).unwrap().blue(), 255);
    assert_eq!(pixels.pixel(350, 25).unwrap().red(), 255);
}

#[test]
fn empty_image_only_scenes_do_not_replace_previous_exports() {
    let dir = tempfile::tempdir().unwrap();
    let base64 = base64::engine::general_purpose::STANDARD;
    let empty_images = [
        format!("data:image/png;base64,{}", base64.encode(solid_png(0))),
        format!(
            "data:image/svg+xml;base64,{}",
            base64.encode(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"/>"#)
        ),
        format!(
            "data:image/svg+xml;base64,{}",
            base64.encode(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><g opacity="0"><rect width="18" height="18"/></g></svg>"#)
        ),
    ];
    for drawing in empty_images
        .iter()
        .map(|data| scene_with_image("", "", data))
        .chain([scene_with_image("", RIGHT_HALF, &split_png([0; 4]))])
    {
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

#[test]
fn long_mermaid_labels_fit_the_viewport_in_vector_and_word_exports() {
    let dir = tempfile::tempdir().unwrap();
    for chart in [
        "xychart-beta\n    title \"Financial quarter results and revenue adjustments made by our team this summer\"\n    x-axis [Jan, Feb, Mar]\n    y-axis \"Revenue\" 0 --> 100\n    bar [35,45,75]",
        "gantt\n    title Sprint 1\n    dateFormat YYYY-MM-DD\n    section Review\n    Collect responses from everyone on the team before we decide whether to ship :a1, 2026-01-01, 5d\n    Code :after a1, 8d",
    ] {
        let md = format!("~~~mermaid\n{chart}\n~~~");
        let note = source(&md, dir.path());
        let svg = svgs(&export::render_html(&note, &Default::default())).remove(0);
        let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).unwrap();
        let size = tree.size().to_int_size();
        assert!((810..2500).contains(&size.width()), "{chart}: {size:?}");
        let mut raster = resvg::tiny_skia::Pixmap::new(size.width(), size.height()).unwrap();
        resvg::render(&tree, Default::default(), &mut raster.as_mut());
        let left_label = raster
            .pixels()
            .chunks_exact(size.width() as usize)
            .any(|row| row[1..32].iter().any(|p| p.alpha() > 0 && p.red() < 200));
        assert!(left_label, "{chart}: the start of the label is missing");
        let bytes = export::render_docx(&note, &Default::default()).unwrap();
        let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
        let media = zip
            .file_names()
            .find(|n| n.ends_with(".png"))
            .unwrap()
            .to_owned();
        let pixels = image::load_from_memory(&part(&mut zip, &media))
            .unwrap()
            .into_rgba8();
        assert!(
            (pixels.width() as f32 / pixels.height() as f32
                - tree.size().width() / tree.size().height())
            .abs()
                < 0.02,
            "{chart}: {:?} vs {:?}",
            pixels.dimensions(),
            tree.size()
        );
        for y in 0..pixels.height() {
            for x in [0, pixels.width() - 1] {
                let p = pixels.get_pixel(x, y);
                assert!(p[3] == 0 || p[0] > 220, "clipped {chart} at {x}, {y}");
            }
        }
    }
}

#[test]
fn mermaid_images_render_from_the_note_folder_or_keep_the_source_with_a_warning() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("our logo.png"), solid_png(255)).unwrap();
    for (src, valid) in [
        ("our%20logo.png", true),
        ("missing.png", false),
        ("https://example.invalid/logo.png", false),
    ] {
        let md = format!(
            "~~~mermaid\nflowchart LR\n A --> B@{{ img: \"{src}\", label: \"Logo\", w: 60, h: 60 }}\n~~~"
        );
        let note = source(&md, dir.path());
        let dest = Destination::selected(dir.path().join("flow.html"), "html");
        let warnings = export_document(
            ExportFormat::Html,
            (&note).into(),
            &Default::default(),
            &dest,
        )
        .unwrap();
        let html = fs::read_to_string(dest.path()).unwrap();
        assert_eq!(warnings.message().is_none(), valid, "{src}");
        if valid {
            let svg = svgs(&html).remove(0);
            assert_eq!(embedded_pngs(&svg).len(), 1);
            assert!(!svg.contains("logo.png"));
        } else {
            assert!(html.contains("flowchart LR") && html.contains(src));
            assert!(svgs(&html).is_empty());
        }
    }
}

#[test]
fn clipped_images_cannot_expose_excluded_pixels_or_share_a_frame_by_accident() {
    let data = split_png([0, 0, 255, 255]);
    let json = format!(
        r#"{{"type":"excalidraw","version":2,"elements":[
            {{"id":"f.a","type":"frame","x":0,"y":0,"width":60,"height":60}},
            {{"id":"f_a","type":"frame","x":180,"y":0,"width":60,"height":60}},
            {{"id":"left","type":"image","fileId":"a","frameId":"f.a","x":0,"y":0,"width":120,"height":60}},
            {{"id":"right","type":"image","fileId":"a","frameId":"f_a","x":120,"y":0,"width":120,"height":60}}
        ],"files":{{"a":{{"id":"a","mimeType":"image/png","dataURL":"{data}"}}}}}}"#
    );
    let tree = Drawing::parse(&json).unwrap().export_tree().unwrap();
    let svg = tree.to_string(&Default::default());
    let images = embedded_pngs(&svg);
    assert_eq!(images.len(), 2);
    for (im, color) in images.iter().zip([[255, 0, 0, 255], [0, 0, 255, 255]]) {
        assert!(im.pixels().any(|p| p.0 == color));
        assert!(im.pixels().all(|p| p.0 == color || p.0 == [0; 4]));
    }
    let mut pixels = resvg::tiny_skia::Pixmap::new(312, 132).unwrap();
    resvg::render(&tree, Default::default(), &mut pixels.as_mut());
    assert_eq!(pixels.pixel(66, 66).unwrap().blue(), 0);
    assert_eq!(pixels.pixel(246, 66).unwrap().red(), 0);
}

#[test]
fn repeated_frame_contents_share_one_payload_unless_the_visible_pixels_change() {
    let dir = tempfile::tempdir().unwrap();
    let data = split_png([0, 0, 255, 255]);
    let json = format!(
        r#"{{"type":"excalidraw","version":2,"elements":[
            {{"id":"a","type":"frame","x":0,"y":0,"width":60,"height":60}},
            {{"id":"b","type":"frame","x":150,"y":0,"width":60,"height":60}},
            {{"id":"c","type":"frame","x":300,"y":0,"width":60,"height":60}},
            {{"id":"first","type":"image","fileId":"img","frameId":"a","x":0,"y":0,"width":120,"height":60}},
            {{"id":"copy","type":"image","fileId":"img","frameId":"b","x":150,"y":0,"width":120,"height":60}},
            {{"id":"flip","type":"image","fileId":"img","frameId":"c","x":300,"y":0,"width":120,"height":60,"scale":[-1,1]}}
        ],"files":{{"img":{{"id":"img","mimeType":"image/png","dataURL":"{data}"}}}}}}"#
    );
    fs::write(dir.path().join("copies.excalidraw"), json).unwrap();
    let note = source("![](copies.excalidraw)", dir.path());
    let svg = svgs(&export::render_html(&note, &Default::default())).remove(0);
    let images = embedded_pngs(&svg);
    assert_eq!(images.len(), 2);
    assert_eq!(svg.matches("<use ").count(), 1);
    assert!(images[0].pixels().all(|p| p[2] == 0));
    assert!(images[1].pixels().all(|p| p[0] == 0));
}

#[test]
fn invalid_crops_and_fully_clipped_artwork_are_rejected() {
    let mut png = Cursor::new(Vec::new());
    image::RgbaImage::from_fn(100, 100, |x, y| {
        image::Rgba([240, 50, 20, if x < 2 && y < 2 { 255 } else { 0 }])
    })
    .write_to(&mut png, image::ImageFormat::Png)
    .unwrap();
    let data = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png.into_inner())
    );
    for props in [
        r#","roundness":{"type":3}"#,
        r#","crop":{"x":0,"y":0,"width":10,"height":10,"naturalWidth":100}"#,
    ] {
        assert!(
            scene_with_image("", props, &data).export_tree().is_err(),
            "{props}"
        );
    }
}

#[test]
fn empty_text_and_transparent_arrows_do_not_change_the_drawing_bounds() {
    let json = r##"{"type":"excalidraw","version":2,"elements":[
        {"type":"rectangle","id":"box","x":0,"y":0,"width":100,"height":100},
        {"type":"text","id":"space","x":62000,"y":0,"width":80,"height":20,"text":"    "},
        {"type":"arrow","id":"edge","x":44000,"y":0,"width":100,"height":30,"strokeColor":"transparent","backgroundColor":"#ff0000","points":[[0,0],[100,30]]}
    ]}"##;
    let tree = Drawing::parse(json).unwrap().export_tree().unwrap();
    assert_eq!(tree.size().width(), 124.);
}

#[test]
fn unsupported_mermaid_html_image_labels_keep_the_source() {
    let dir = tempfile::tempdir().unwrap();
    let note = source(
        "~~~mermaid\nflowchart LR\nA[\"<img src='icon.png' width='32'/>\"] --> B\n~~~",
        dir.path(),
    );
    let dest = Destination::selected(dir.path().join("diagram"), "html");
    let warnings = export_document(
        ExportFormat::Html,
        (&note).into(),
        &Default::default(),
        &dest,
    )
    .unwrap();
    assert!(warnings.message().unwrap().contains("Mermaid"));
    let page = fs::read_to_string(dest.path()).unwrap();
    assert!(page.contains("icon.png") && page.contains("flowchart LR"));
    assert!(svgs(&page).is_empty());
}
