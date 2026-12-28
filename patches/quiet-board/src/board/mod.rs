//! 画板: a whiteboard ported from Excalidraw (MIT,
//! github.com/excalidraw/excalidraw @ 3a317b55f508815d10a4c12acca99df30f026521).
//! Model, geometry, editing algorithms and history live here, free of GPUI;
//! tools, rendering and chrome live in the app's `board` module. Each file
//! names the upstream file it ports. See docs/design/whiteboard-excalidraw.md.

pub use crate::board_model::{consts, math, types};

pub mod actions;
pub mod app_state;
pub mod arrow_text;
pub mod binding;
pub mod bounds;
pub mod collision;
pub mod color;
pub mod deconstruct;
pub mod display;
pub mod drag;
pub mod elbow;
pub mod embeddable;
pub mod export_svg;
pub mod font_subset;
pub mod fractional_index;
pub mod frame;
pub mod freehand;
pub mod groups;
pub mod handles;
pub mod heading;
pub mod history;
pub mod json;
pub mod linear;
pub mod mutate;
pub mod new_element;
pub mod random;
pub mod rough;
pub mod resize;
pub mod restore;
pub mod scene;
pub mod selection;
pub mod shape;
pub mod size_helpers;
pub mod sticky;
pub mod text;
pub mod text_measure;
pub mod text_wrapping;
pub mod utils;
pub mod zindex;
pub mod align;
pub mod duplicate;
pub mod eraser;
pub mod lasso;
pub mod snapping;
pub mod clipboard;
pub mod image;
pub mod viewport;
pub mod grid;
pub mod text_edit;
