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
