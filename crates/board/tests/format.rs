use board::{Drawing, EMPTY, Shape};
use serde_json::{Value, json};

fn save(d: &Drawing) -> Value {
    serde_json::from_str(&d.serialize().unwrap()).unwrap()
}

#[test]
fn unsupported_records_cannot_be_overwritten() {
    for data in [
        json!({"type":"excalidraw","version":3,"elements":[]}),
        json!({"type":"excalidraw","version":2,"elements":[{"id":"a","type":"unknown"}]}),
        json!({"type":"excalidraw","version":2,"elements":[{"id":"a","type":"ellipse"},{"id":"a","type":"ellipse"}]}),
    ] {
        let scene = Drawing::parse(&data.to_string()).unwrap();
        assert!(scene.readonly());
        assert!(scene.serialize().is_err());
    }
    for bad in ["", "{}", r#"{"type":"excalidraw","version":2}"#] {
        assert!(Drawing::parse(bad).is_err());
    }
}

#[test]
fn preserve_metadata_files_and_unknown_fields() {
    let mut scene = Drawing::parse(EMPTY).unwrap();
    let id = scene.draw(Shape::Rect, &[[2., 3.], [60., 90.]]);
    let mut doc = save(&scene);
    doc["vendor"] = json!({"a":45});
    doc["appState"]["extra"] = json!("saved");
    doc["files"]["abc"] =
        json!({"id":"abc","mimeType":"image/png","dataURL":"data:image/png;base64,AA=="});
    doc["elements"][0]["customData"] = json!({"a":"kept"});
    doc["elements"][0]["experimental"] = json!([1, 2]);
    let mut scene = Drawing::parse(&doc.to_string()).unwrap();
    assert_eq!(save(&scene), doc);
    scene.translate(&[id].into(), [8., 12.]);
    let result = save(&scene);
    for key in ["vendor", "appState", "files"] {
        assert_eq!(result[key], doc[key])
    }
    for key in ["customData", "experimental"] {
        assert_eq!(result["elements"][0][key], doc["elements"][0][key])
    }
    assert_eq!(result["elements"][0]["x"].as_f64(), Some(10.));
}

#[test]
fn editable_shapes_round_trip_and_undo() {
    let mut scene = Drawing::parse(EMPTY).unwrap();
    for shape in [
        Shape::Rect,
        Shape::Diamond,
        Shape::Ellipse,
        Shape::Line,
        Shape::Arrow,
        Shape::Pen,
    ] {
        scene.draw(shape, &[[55., 5.], [10., 42.], [0., 90.]]);
    }
    let id = scene.label(None, [2., 3.], "一张图".into());
    scene.label(Some(&id), [0., 0.], "Moonlit".into());
    let mut loaded = Drawing::parse(&scene.serialize().unwrap()).unwrap();
    assert_eq!(loaded.text(&id), Some("Moonlit"));
    let original = loaded.clone();
    loaded.delete([id].into());
    assert_eq!(save(&loaded)["elements"].as_array().unwrap().len(), 6);
    let undo = loaded.changes_since(&original).unwrap();
    let redo = loaded.apply(undo);
    assert_eq!(save(&loaded), save(&original));
    loaded.apply(redo);
    assert_eq!(save(&loaded)["elements"].as_array().unwrap().len(), 6);
}

#[test]
fn editing_wrapped_text_retains_width_and_original_content() {
    let mut drawing = Drawing::parse(EMPTY).unwrap();
    let id = drawing.label(None, [1., 2.], "old".into());
    let mut doc = save(&drawing);
    doc["elements"][0]["autoResize"] = json!(false);
    doc["elements"][0]["width"] = json!(60);
    let mut drawing = Drawing::parse(&doc.to_string()).unwrap();
    let text = "a much longer line with words";
    drawing.label(Some(&id), [0., 0.], text.into());
    let result = save(&drawing);
    let element = &result["elements"][0];
    assert_eq!(element["width"], 60);
    assert_eq!(element["originalText"], text);
    assert!(element["text"].as_str().unwrap().contains('\n'));
    let loaded = Drawing::parse(&result.to_string()).unwrap();
    assert_eq!(loaded.text(&id), Some(text));
}

#[test]
fn delete_one_binding_preserves_the_other_bindings_metadata() {
    let mut drawing = Drawing::parse(EMPTY).unwrap();
    let container = drawing.draw(Shape::Rect, &[[0., 0.], [100., 100.]]);
    let first = drawing.draw(Shape::Arrow, &[[105., 50.], [180., 50.]]);
    let second = drawing.draw(Shape::Arrow, &[[105., 70.], [180., 70.]]);
    let mut doc = save(&drawing);
    doc["elements"][0]["boundElements"] = json!([
        {"type":"arrow","id":first},
        {"type":"arrow","id":second,"extra":"keep"}
    ]);
    for i in 1..=2 {
        doc["elements"][i]["startBinding"] =
            json!({"elementId":container,"mode":"orbit","fixedPoint":[1.,0.5]});
    }
    let mut drawing = Drawing::parse(&doc.to_string()).unwrap();
    drawing.delete([first].into());
    let result = save(&drawing);
    assert_eq!(
        result["elements"][0]["boundElements"],
        json!([{"type":"arrow","id":second,"extra":"keep"}])
    );
}

#[test]
fn bindings_follow_moved_elements_after_reopen() {
    let mut d = Drawing::parse(EMPTY).unwrap();
    let a = d.draw(Shape::Rect, &[[0., 0.], [100., 100.]]);
    let b = d.draw(Shape::Rect, &[[300., 0.], [400., 100.]]);
    let arrow = d.draw(Shape::Arrow, &[[102., 50.], [298., 50.]]);
    d.write_text(Some(&a), [0., 0.], "Start".into(), &Default::default());
    let text = d.text_target(&a).unwrap();
    assert_eq!(d.text(&text), Some("Start"));
    let mut d = Drawing::parse(&d.serialize().unwrap()).unwrap();
    let old = d.bounds(&arrow).unwrap();
    let label = d.bounds(&text).unwrap();
    d.translate(&[a.clone()].into(), [40., 0.]);
    let new = d.bounds(&arrow).unwrap();
    assert!((d.bounds(&text).unwrap()[0] - label[0] - 40.).abs() < 1.);
    let data = save(&d);
    let line = data["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == arrow)
        .unwrap();
    assert_eq!(line["startBinding"]["elementId"], a);
    assert_eq!(line["endBinding"]["elementId"], b);
    assert!(new[0] > old[0] + 30., "{old:?} -> {new:?}");
    d.transform(
        &[arrow.clone()].into(),
        board::Grip::Vertex(1),
        [298., 50.],
        [200., 220.],
        false,
        1.,
    );
    let data = save(&d);
    let line = data["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == arrow)
        .unwrap();
    assert!(line["endBinding"].is_null());
}

#[test]
fn layer_order_and_group_identity_survive_clipboard_and_disk() {
    use board::Edit::*;
    let mut d = Drawing::parse(EMPTY).unwrap();
    let a = d.draw(Shape::Rect, &[[0., 0.], [100., 100.]]);
    let b = d.draw(Shape::Ellipse, &[[120., 30.], [200., 100.]]);
    let mut d = Drawing::parse(&d.serialize().unwrap()).unwrap();
    d.edit([a.clone()].into(), Front);
    assert_eq!(save(&d)["elements"][1]["id"], a);
    let mut d = Drawing::parse(&d.serialize().unwrap()).unwrap();
    let ids = d.select_all();
    assert_eq!(ids.len(), 2);
    d.edit(ids.clone(), Top);
    assert_eq!(d.bounds(&a).unwrap()[1], d.bounds(&b).unwrap()[1]);
    d.edit(ids.clone(), Group);
    assert_eq!(d.group(a.clone()), ids);
    let copied = d.copy(&ids);
    let pasted = d.paste(&copied, [400., 300.], &Default::default());
    assert_eq!(pasted.len(), 2);
    assert!(ids.is_disjoint(&pasted));
    assert_eq!(d.group(pasted.first().unwrap().clone()), pasted);
    let duplicate = d.edit(ids.clone(), Duplicate);
    assert_eq!(duplicate.len(), 2);
    assert!(ids.is_disjoint(&duplicate));
    d.edit(ids.clone(), Ungroup);
    assert_eq!(d.group(a.clone()).len(), 1);
    d.edit(ids.clone(), Lock);
    assert_eq!(d.select_all().len(), 4);
    d.edit(Default::default(), UnlockAll);
    assert_eq!(d.select_all().len(), 6);
}

#[test]
fn pictures_and_export_round_trip() {
    let mut d = Drawing::parse(EMPTY).unwrap();
    let png = d.export(false).unwrap();
    let id = d.picture(board::Picture::decode(&png).unwrap(), [0., 0.]);
    let mut e = Drawing::parse(EMPTY).unwrap();
    e.paste(&d.copy(&[id].into()), [0., 0.], &Default::default());
    let doc = save(&e);
    let key = doc["elements"][0]["fileId"].as_str().unwrap();
    assert!(
        doc["files"][key]["dataURL"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    let reopened = Drawing::parse(&e.serialize().unwrap()).unwrap();
    assert!(
        String::from_utf8(reopened.export(true).unwrap())
            .unwrap()
            .contains("data:image/png")
    );
    assert!(reopened.export(false).unwrap().starts_with(b"\x89PNG"));
}

#[test]
fn geometry_and_document_styles_survive_reload() {
    use board::{Grip, HandleType, Property};
    let mut d = Drawing::parse(EMPTY).unwrap();
    let id = d.draw(
        Shape::Rect,
        &[
            [0., 0.],
            board::constrain(Shape::Rect, [0., 0.], [100., 45.]),
        ],
    );
    let ids = [id.clone()].into();
    let handles = d.handles(&ids, 1.);
    assert_eq!(handles.len(), 9);
    let (grip, p) = handles
        .iter()
        .find(|(_, p)| p[0] > 100. && p[1] > 100.)
        .unwrap();
    d.transform(&ids, *grip, *p, [p[0] + 30., p[1] + 30.], false, 1.);
    assert!(d.bounds(&id).unwrap()[2] > 125.);
    let (grip, p) = handles
        .iter()
        .find(|(g, _)| *g == Grip::Size(HandleType::Rotation))
        .unwrap();
    d.transform(&ids, *grip, *p, [200., 80.], false, 1.);
    d.style(&ids, &Property::Opacity(50.));
    let line = d.draw(Shape::Line, &[[200., 0.], [300., 0.]]);
    let selected = [line].into();
    d.transform(
        &selected,
        Grip::Insert(1),
        [250., 0.],
        [250., 50.],
        false,
        1.,
    );
    assert!(save(&d)["elements"][1]["roundness"].is_object());
    d.edit(selected, board::Edit::Curve);
    let doc = save(&Drawing::parse(&d.serialize().unwrap()).unwrap());
    assert!(doc["elements"][0]["angle"].as_f64().unwrap() > 0.);
    assert_eq!(doc["elements"][0]["opacity"].as_f64(), Some(50.));
    assert_eq!(doc["elements"][1]["points"].as_array().unwrap().len(), 3);
    assert!(doc["elements"][1]["roundness"].is_null());
}

#[test]
fn frame_membership_and_lock_do_not_change_groups() {
    use board::Edit;
    let mut d = Drawing::parse(EMPTY).unwrap();
    let id = d.draw(Shape::Sticky, &[[0., 0.], [140., 140.]]);
    d.write_text(Some(&id), [0., 0.], "Ideas".into(), &Default::default());
    let other = d.draw(Shape::Rect, &[[320., 0.], [380., 80.]]);
    let frame = d.draw(Shape::Frame, &[[-10., -10.], [160., 160.]]);
    let saved = save(&d);
    let note = saved["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == id)
        .unwrap();
    assert_eq!(note["type"], "stickynote");
    assert_eq!(note["frameId"], frame);
    d.translate(&[frame.clone()].into(), [40., 20.]);
    assert_eq!(d.bounds(&id).unwrap()[0], 40.);
    d.translate(&[other.clone()].into(), [-260., 40.]);
    d.drop_into_frame(&[other.clone()].into(), [80., 60.]);
    let doc = save(&d);
    let child = doc["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == other)
        .unwrap();
    assert_eq!(child["frameId"], frame);
    d.edit([id.clone(), other.clone()].into(), Edit::Lock);
    let mut d = Drawing::parse(&d.serialize().unwrap()).unwrap();
    d.edit(Default::default(), Edit::UnlockAll);
    assert_eq!(d.group(id).len(), 1);
    assert_eq!(d.group(other).len(), 1);
}

#[test]
fn distribution_keeps_bound_text_centered() {
    let mut d = Drawing::parse(EMPTY).unwrap();
    let mut ids = board::Selection::new();
    for x in [0., 210., 340.] {
        let id = d.draw(Shape::Rect, &[[x, 0.], [x + 100., 70.]]);
        d.write_text(Some(&id), [x, 0.], "Label".into(), &Default::default());
        ids.insert(id);
    }
    d.edit(ids.clone(), board::Edit::DistributeX);
    let mut xs = vec![];
    for id in ids {
        let bounds = d.bounds(&id).unwrap();
        let text = d.bounds(&d.text_target(&id).unwrap()).unwrap();
        assert!(
            (bounds[0] + bounds[2] - text[0] - text[2]).abs() < 1.,
            "{bounds:?} {text:?}"
        );
        xs.push(bounds[0]);
    }
    xs.sort_by(f64::total_cmp);
    assert_eq!(xs, vec![0., 170., 340.]);
}

#[test]
fn imported_artwork_is_visible_in_png_export() {
    let svg=br##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><rect width="32" height="32" fill="#ff0000"/></svg>"##;
    let mut d = Drawing::parse(EMPTY).unwrap();
    d.picture(board::Picture::decode(svg).unwrap(), [0., 0.]);
    let image = image::load_from_memory(&d.export(false).unwrap())
        .unwrap()
        .into_rgba8();
    let pixel = image.get_pixel(image.width() / 2, image.height() / 2);
    assert_eq!(pixel.0, [255, 0, 0, 255]);
}

#[test]
fn duplicate_sticky_keeps_its_own_multiline_label_after_reopen() {
    let mut scene = Drawing::parse(EMPTY).unwrap();
    let center = [180., 150.];
    let corners = board::shape_corners(
        Shape::Sticky,
        center,
        center,
        board::TransformKeys {
            shift: false,
            alt: false,
            zoom: 2.,
        },
    );
    assert_eq!(corners, [[55., 25.], [305., 275.]]);
    let original = scene.draw(Shape::Sticky, &corners);
    scene.write_text(
        Some(&original),
        center,
        "first\nsecond".into(),
        &Default::default(),
    );
    let ids = scene.duplicate_at_origin(&[original.clone()].into());
    let copy = ids.first().unwrap().clone();
    assert_ne!(copy, original);
    assert_eq!(scene.bounds(&original), scene.bounds(&copy));
    scene.translate(&ids, [300., 0.]);
    let mut scene = Drawing::parse(&scene.serialize().unwrap()).unwrap();
    assert!(!scene.readonly());
    let label = scene.text_target(&copy).unwrap();
    assert_eq!(scene.text(&label), Some("first\nsecond"));
    scene.write_text(Some(&label), center, "changed".into(), &Default::default());
    assert_eq!(
        scene.text(&scene.text_target(&original).unwrap()),
        Some("first\nsecond")
    );
    assert_eq!(scene.text(&label), Some("changed"));
}

#[test]
fn paste_plain_preserves_paragraphs_in_one_element() {
    let mut scene = Drawing::parse(EMPTY).unwrap();
    let text = "first\nsecond";
    let ids = scene.paste_at(text, [0., 0.], &Default::default(), false, 800.);
    assert_eq!(ids.len(), 2);
    let plain = scene.paste_at(text, [0., 0.], &Default::default(), true, 800.);
    assert_eq!(plain.len(), 1);
    let scene = Drawing::parse(&scene.serialize().unwrap()).unwrap();
    assert_eq!(scene.text(plain.first().unwrap()), Some(text));
}

#[test]
fn erasing_a_frame_detaches_external_connectors() {
    let mut scene = Drawing::parse(EMPTY).unwrap();
    scene.draw(Shape::Rect, &[[0., 0.], [100., 100.]]);
    let frame = scene.draw(Shape::Frame, &[[-10., -10.], [110., 110.]]);
    let target = scene.draw(Shape::Rect, &[[300., 0.], [400., 100.]]);
    let arrow = scene.draw(Shape::Arrow, &[[102., 50.], [298., 50.]]);
    let connector = |scene: &Drawing| {
        save(scene)["elements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == arrow)
            .unwrap()
            .clone()
    };
    assert!(connector(&scene)["startBinding"].is_object());
    scene.erase(&[frame].into());
    let scene = Drawing::parse(&scene.serialize().unwrap()).unwrap();
    let line = connector(&scene);
    assert!(line["startBinding"].is_null());
    assert_eq!(line["endBinding"]["elementId"], target);
}

#[test]
fn polyline_size_includes_intermediate_vertices() {
    let mut scene = Drawing::parse(EMPTY).unwrap();
    scene.draw(Shape::Line, &[[50., 20.], [170., 77.], [270., 19.]]);
    let element = &save(&scene)["elements"][0];
    assert_eq!(element["width"], 220);
    assert_eq!(element["height"], 58);
}

#[test]
fn normalized_geometry_survives_translation_and_reopen() {
    let input = json!({"type":"excalidraw","version":2,"elements":[
        {"id":"rect","type":"rectangle","x":100,"y":20,"width":-40,"height":50},
        {"id":"line","type":"line","x":10,"y":10,"width":95,"height":10,"points":[[5,0],[100,10]]}
    ]});
    let mut d = Drawing::parse(&input.to_string()).unwrap();
    assert_eq!(save(&d), input);
    d.translate(&["rect".into(), "line".into()].into(), [10., 0.]);
    let out = save(&d);
    assert_eq!(out["elements"][0]["x"].as_f64(), Some(70.));
    assert_eq!(out["elements"][1]["x"].as_f64(), Some(25.));
    let reopened = Drawing::parse(&out.to_string()).unwrap();
    for id in ["rect", "line"] {
        assert_eq!(reopened.bounds(id), d.bounds(id));
    }
}

#[test]
fn reload_undo_and_redo_restore_distinct_documents() {
    let mut d = Drawing::parse(EMPTY).unwrap();
    d.picture(
        board::Picture::decode(&d.export(false).unwrap()).unwrap(),
        [0., 0.],
    );
    let before = save(&d);
    let mut disk = json!({"type":"excalidraw","version":2,"elements":[],"vendor":42});
    disk["appState"] = json!({"gridModeEnabled":true,"gridSize":32,"gridStep":4});
    let mut current = Drawing::parse(&disk.to_string()).unwrap();
    let redo = current.apply(board::Undo::Reload(d));
    assert_eq!(save(&current), before);
    current.apply(redo);
    assert_eq!(save(&current), disk);
    assert!(current.grid);
    assert_eq!((current.grid_size, current.grid_step), (32., 4.));
    let id = current.draw(Shape::Rect, &[[0., 0.], [64., 64.]]);
    let ids = [id.clone()].into();
    current.nudge(&ids, [1., 0.], false);
    current.nudge(&ids, [0., 1.], true);
    let before = current.clone();
    current.grid = false;
    current.nudge(&ids, [0., 1.], true);
    let b = current.bounds(&id).unwrap();
    assert_eq!([b[0], b[1]], [32., 6.]);
    assert_eq!(save(&current)["appState"]["gridModeEnabled"], false);
    current.apply(current.changes_since(&before).unwrap());
    assert_eq!(save(&current), save(&before));
}

#[test]
fn drag_preview_uses_absolute_distance_and_matches_commit() {
    let mut d = Drawing::parse(EMPTY).unwrap();
    let id = d.draw(Shape::Rect, &[[0., 0.], [60., 60.]]);
    d.draw(Shape::Rect, &[[150., 0.], [210., 60.]]);
    let arrow = d.draw(Shape::Arrow, &[[62., 30.], [148., 30.]]);
    let ids = [id].into();
    let (below, moving, connectors) = d.drag_layers(&ids);
    assert!(below.bounds(&arrow).is_none() && moving.bounds(&arrow).is_none());
    let mut connectors = connectors.unwrap();
    let area = [-10., -10., 240., 160.];
    let mut preview = board::DragPreview::new(&d, &ids);
    preview.move_to([40., 40.]);
    preview.move_to([12., 8.]);
    let next = preview.finish();
    let frame = next.render(area, 1., false).unwrap();
    connectors.at([40., 40.]);
    let links = connectors.at([12., 8.]);
    d.translate(&ids, [12., 8.]);
    assert!(frame.buffer() == d.render(area, 1., false).unwrap().buffer());
    assert_eq!(links.bounds(&arrow), d.bounds(&arrow));
    let old = d.bounds(&arrow).unwrap();
    d.nudge(&ids, [1., 0.], true);
    assert!(d.bounds(&arrow).unwrap()[0] > old[0]);
    let before = d.bounds(&arrow);
    d.nudge(&[arrow.clone()].into(), [0., 1.], true);
    assert_eq!(d.bounds(&arrow), before);
}

#[test]
fn svg_text_is_rendered_and_exported_with_fonts() {
    let svg=br#"<svg xmlns="http://www.w3.org/2000/svg" width="140" height="40"><text x="5" y="32" font-size="28">Moonlit</text></svg>"#;
    let mut d = Drawing::parse(EMPTY).unwrap();
    d.picture(board::Picture::decode(svg).unwrap(), [0., 0.]);
    let image = image::load_from_memory(&d.export(false).unwrap())
        .unwrap()
        .into_rgba8();
    assert!(image.pixels().filter(|p| p[3] > 128 && p[0] < 100).count() > 100);
    let wide = d.label(None, [0., 100.], "WWWW".into());
    let narrow = d.label(None, [0., 160.], "iiii".into());
    assert!(d.bounds(&wide).unwrap()[2] > d.bounds(&narrow).unwrap()[2]);
    assert!(
        String::from_utf8(d.export(true).unwrap())
            .unwrap()
            .contains("data:font/ttf;base64,")
    );
}

#[test]
fn small_camera_jpeg_respects_orientation() {
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
        .encode_image(&image::RgbImage::new(24, 12))
        .unwrap();
    let exif = b"Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
    let len = (exif.len() as u16 + 2).to_be_bytes();
    jpeg.splice(
        2..2,
        [0xff, 0xe1, len[0], len[1]]
            .into_iter()
            .chain(exif.iter().copied()),
    );
    let mut d = Drawing::parse(EMPTY).unwrap();
    let id = d.picture(board::Picture::decode(&jpeg).unwrap(), [0., 0.]);
    let [x, y, r, b] = d.bounds(&id).unwrap();
    assert_eq!(b - y, 2. * (r - x));
}

#[test]
fn pasted_image_repairs_missing_data_without_losing_file_metadata() {
    let mut src = Drawing::parse(EMPTY).unwrap();
    let png = src.export(false).unwrap();
    let id = src.picture(board::Picture::decode(&png).unwrap(), [0., 0.]);
    let clipboard = src.copy(&[id].into());
    let mut raw = save(&src);
    let key = raw["elements"][0]["fileId"].as_str().unwrap().to_owned();
    let data = raw["files"][&key]["dataURL"].take();
    raw["files"][&key]["custom"] = json!("preserved");
    raw["files"][&key]["mimeType"] = json!("application/octet-stream");
    for (paste, missing) in [(true, Value::Null), (true, json!("")), (false, json!(""))] {
        raw["files"][&key]["dataURL"] = missing;
        if raw["files"][&key]["dataURL"].is_string() {
            raw["files"][&key]["path"] = json!(".assets/photo.png");
        }
        let mut dst = Drawing::parse(&raw.to_string()).unwrap();
        let original = dst.clone();
        if paste {
            dst.paste(&clipboard, [400., 0.], &Default::default());
        } else {
            dst.picture(board::Picture::decode(&png).unwrap(), [400., 0.]);
        }
        let saved = save(&dst);
        assert_eq!(saved["files"][&key]["dataURL"], data);
        assert_eq!(saved["files"][&key]["mimeType"], "image/png");
        assert_eq!(saved["files"][&key]["custom"], "preserved");
        let reopened = Drawing::parse(&saved.to_string()).unwrap();
        assert!(
            String::from_utf8(reopened.export(true).unwrap())
                .unwrap()
                .contains("data:image/png")
        );
        let redo = dst.apply(dst.changes_since(&original).unwrap());
        assert_eq!(save(&dst), raw);
        dst.apply(redo);
        assert_eq!(save(&dst), saved);
    }
}

#[test]
fn moving_a_frame_previews_its_external_arrow_and_rewraps_its_label() {
    let mut d = Drawing::parse(EMPTY).unwrap();
    let left = d.draw(Shape::Rect, &[[0., 0.], [100., 100.]]);
    let frame = d.draw(Shape::Frame, &[[-20., -20.], [120., 120.]]);
    d.draw(Shape::Rect, &[[800., 0.], [900., 100.]]);
    let arrow = d.draw(Shape::Arrow, &[[102., 50.], [798., 50.]]);
    d.write_text(
        Some(&arrow),
        [450., 50.],
        "The quick brown fox jumps over the lazy dog".into(),
        &Default::default(),
    );
    let label = d.text_target(&arrow).unwrap();
    let height = |d: &Drawing| {
        let [_, top, _, bottom] = d.bounds(&label).unwrap();
        bottom - top
    };
    let ids = [frame].into();
    let (below, moving, connectors) = d.drag_layers(&ids);
    assert!(below.bounds(&arrow).is_none() && moving.bounds(&arrow).is_none());
    let mut connectors = connectors.unwrap();
    let area = [-45., -70., 950., 250.];
    let mut preview = board::DragPreview::new(&d, &ids);
    let delta = [530., 0.];
    let initial = height(&d);
    let before = d.bounds(&arrow).unwrap();
    preview.move_to(delta);
    let next = preview.finish();
    let render = next.render(area, 1., false).unwrap();
    let mut moved = d.clone();
    moved.translate(&ids, delta);
    assert_eq!(moved.bounds(&left).unwrap()[0], 530.);
    assert!(moved.bounds(&arrow).unwrap()[0] > before[0] + 500.);
    assert!(height(&moved) > initial);
    let links = connectors.at(delta);
    assert_eq!(height(links), height(&moved));
    assert_eq!(links.bounds(&arrow), moved.bounds(&arrow));
    assert!(render.buffer() == moved.render(area, 1., false).unwrap().buffer());
    let mut nudged = d.clone();
    nudged.grid = true;
    nudged.grid_size = 90.;
    for _ in 0..6 {
        nudged.nudge(&ids, [1., 0.], false);
    }
    assert!(height(&nudged) > initial);
}

#[test]
fn reject_collapsed_geometry_after_grid_snapping() {
    let start = board::grid_point([3., 2.], Some(20.));
    let end = board::grid_point([8., 5.], Some(20.));
    for kind in [
        Shape::Rect,
        Shape::Diamond,
        Shape::Ellipse,
        Shape::Arrow,
        Shape::Line,
        Shape::Frame,
    ] {
        assert!(!board::can_place(kind, &[start, end]));
    }
    assert!(!board::can_place(Shape::Rect, &[start, [20., 0.]]));
    assert!(board::can_place(Shape::Arrow, &[start, [20., 0.]]));
    assert!(board::can_place(Shape::Line, &[start, [0., 20.], start]));
    assert!(board::can_place(Shape::Pen, &[start, start]));
}
