//! Clipboard serialization, selection and paste placement from Excalidraw
//! clipboard.ts, App.addElementsFromPasteOrLibrary and actionClipboard.tsx
//! at 3a317b5, via Quiet MD.

use super::restore::{restore_elements, RestoreOpts};
use super::text_measure::Measure;
use super::app_state::AppState;
use super::binding::BindingHooks;
use super::bounds::get_common_bounds;
use super::consts::*;
use super::duplicate::{DuplicateMode, duplicate_elements};
use super::fractional_index::sync_moved_indices;
use super::frame::{add_elements_to_frame, elements_are_in_frame_bounds, filter_elements_eligible_as_frame_children};
use super::json::{element_to_json, file_to_json};
use super::math::Point;
use super::mutate::{mutate_element, new_element_with};
use super::scene::Scene;
use super::selection::{SelectedOpts, SelectionState, exclude_elements_in_frames_from_selection, get_selected_elements, get_selection_state_for_elements};
use super::text::redraw_text_bounding_box;
use super::types::{Element, FileData};
use super::utils::{array_to_map, get_grid_point};
use rustc_hash::FxHashSet;
use serde_json::Value;
use std::collections::BTreeMap;

/// `actionCopy`'s elements: the selection with bound text and frame
/// children.
pub fn get_elements_to_copy<'a>(elements: &'a [Element], app: &AppState) -> Vec<&'a Element> {
    get_selected_elements(elements, &app.selected_element_ids, SelectedOpts { include_bound_text_element: true, include_elements_in_frames: true })
}

/// `serializeAsClipboardJSON`: `{"type":"excalidraw/clipboard","elements":
/// […],"files":{…}}`. Elements in a frame that isn't copied lose their
/// `frameId`; `files` (when given) keeps those of the copied images.
pub fn serialize_as_clipboard_json(elements: &[&Element], files: Option<&BTreeMap<String, FileData>>) -> String {
    let frames: FxHashSet<&str> = elements.iter().filter(|e| e.is_frame_like()).map(|e| e.id.as_str()).collect();
    let mut out = format!("{{\"type\":{},\"elements\":[", Value::from(EXPORT_DATA_TYPE_CLIPBOARD));
    for (i, e) in elements.iter().enumerate() {
        if i > 0 { out.push(','); }
        // `getContainingFrame` looks the frame up among the copied elements
        // (pasting drops a frameId whose frame isn't pasted along)
        let outside = e.frame_id.as_deref().is_some_and(|f| !frames.contains(f));
        if outside {
            let mut c = (*e).clone();
            mutate_element(&mut c, |c| c.frame_id = None);
            out.push_str(&element_to_json(&c));
        } else {
            out.push_str(&element_to_json(e));
        }
    }
    out.push(']');
    if let Some(files) = files {
        out.push_str(",\"files\":{");
        let mut first = true;
        let mut seen = FxHashSet::default();
        for e in elements.iter().filter(|e| e.is_initialized_image()) {
            let id = e.image().and_then(|i| i.file_id.as_deref()).unwrap();
            let Some(f) = files.get(id) else { continue };
            if !seen.insert(id) { continue; }
            if !first { out.push(','); }
            first = false;
            out.push_str(&format!("{}:{}", Value::from(id), file_to_json(f)));
        }
        out.push('}');
    }
    out.push('}');
    out
}
/// elements (invisible ones deleted, bindings not repaired).
pub fn restore_pasted_elements(raw: &Value) -> Vec<Element> {
    restore_elements(Some(raw), None, &RestoreOpts { delete_invisible_elements: true, ..Default::default() })
}

/// Options of a paste / library insert.
pub struct PasteOpts<'a> {
    /// Where to center the elements (the cursor, or the view's center).
    pub scene_point: Point,
    /// `getEffectiveGridSize`.
    pub grid_size: Option<f64>,
    /// Keep the seeds (plain paste, a scene dropped at a point).
    pub retain_seed: bool,
    pub preserve_frame_children_order: bool,
    /// The top-layer frame under the point (`getTopLayerFrameAtSceneCoords`).
    pub top_layer_frame: Option<&'a str>,
    /// Into the frame whole or not at all (a chart, a Mermaid diagram): only
    /// when all of it fits inside, not each element that overlaps (upstream).
    pub whole: bool,
    pub measure: &'a dyn Measure,
    pub hooks: &'a dyn BindingHooks,
}

/// What a paste did: the duplicates' ids and the selection to set.
#[derive(Clone, Debug, PartialEq)]
pub struct PasteResult { pub duplicated: Vec<String>, pub selection: SelectionState }

/// `addElementsFromPasteOrLibrary` + `duplicateAtSceneCoords`: duplicates
/// `elements` centered on the point (snapped to the grid) into the scene,
/// into the frame there, relays labels, adds missing files and returns the
/// selection (the duplicates, not those inside duplicated frames). None if
/// nothing to paste.
pub fn add_elements_from_paste_or_library(scene: &mut Scene, files_store: &mut BTreeMap<String, FileData>, elements: &[Element],
    files: Option<&BTreeMap<String, FileData>>, app: &AppState, o: &PasteOpts) -> Option<PasteResult> {
    if elements.is_empty() { return None; }
    let map = array_to_map(elements);
    let [min_x, min_y, max_x, max_y] = get_common_bounds(elements.iter(), &map);
    let (dx, dy) = (o.scene_point[0] - (max_x - min_x) / 2., o.scene_point[1] - (max_y - min_y) / 2.);
    let [gx, gy] = get_grid_point(dx, dy, o.grid_size);
    let moved: Vec<Element> = elements.iter().map(|e| new_element_with(e, |e| { e.x += gx - min_x; e.y += gy - min_y; }, false)).collect();
    let dup = duplicate_elements(&moved, DuplicateMode::Everything { preserve_frame_children_order: o.preserve_frame_children_order }, !o.retain_seed, None, o.hooks);
    let duplicated = dup.duplicated_elements;
    let ids: Vec<String> = duplicated.iter().map(|e| e.id.clone()).collect();
    let set: FxHashSet<String> = ids.iter().cloned().collect();
    let mut next: Vec<Element> = scene.elements_including_deleted().to_vec();
    next.extend(duplicated.iter().cloned());
    sync_moved_indices(&mut next, &set);
    if let Some(frame_id) = o.top_layer_frame && let Some(frame) = scene.get_element(frame_id).cloned() {
        // `whole`: a chart pasted across the frame's edge stayed half outside,
        // its tallest bar, title and axis clipped away by the frame
        let eligible: Vec<String> = {
            let m = array_to_map(&next);
            let pasted: Vec<&Element> = duplicated.iter().filter(|e| !e.is_frame_like() && !e.frame_id.as_deref().is_some_and(|f| set.contains(f))).collect();
            if o.whole && (pasted.is_empty() || !elements_are_in_frame_bounds(&pasted, &frame, &m)) { vec![] }
            else { filter_elements_eligible_as_frame_children(&duplicated, &frame, &m).iter().map(|e| e.id.clone()).collect() }
        };
        if !eligible.is_empty() { add_elements_to_frame(&mut next, &eligible, frame_id); }
    }
    scene.replace_all_elements(next);
    for id in &ids {
        let Some(t) = scene.get_element(id).filter(|e| e.is_text() && e.is_bound_to_container()).cloned() else { continue };
        let c = t.container_id().map(str::to_owned);
        redraw_text_bounding_box(scene, &t, c.as_deref(), o.measure);
    }
    if let Some(files) = files { add_missing_files(files_store, files); }
    let all = scene.elements_including_deleted();
    let dups: Vec<&Element> = ids.iter().filter_map(|id| all.iter().find(|e| &e.id == id)).collect();
    let targets = exclude_elements_in_frames_from_selection(&dups);
    let selection = get_selection_state_for_elements(&targets, all, app, false);
    Some(PasteResult { duplicated: ids, selection })
}

/// `addMissingFiles`: files not known yet (or known without data) are added.
pub fn add_missing_files(store: &mut BTreeMap<String, FileData>, files: &BTreeMap<String, FileData>) {
    for (id, f) in files {
        if store.get(id).is_none_or(|s| s.data_url.is_none() && s.path.is_none()) { store.insert(id.clone(), f.clone()); }
    }
}
