//! 画板's data, below its engine (`board`): the elements and their files
//! (`types`), the geometry they are measured in (`math`), upstream's constants
//! (`consts`), and one scene as a document holds it (`Board`). Reading and
//! writing scenes is `whiteboard`'s, everything done to them `board`'s.

pub mod consts;
pub mod math;
pub mod types;

use consts::*;

/// The app state that travels with a file (`cleanAppStateForExport`: the
/// `export: true` fields of `APP_STATE_STORAGE_CONF`).
#[derive(Clone, Debug, PartialEq)]
pub struct ExportedAppState {
    pub view_background_color: String,
    pub grid_size: f64,
    pub grid_step: f64,
    pub grid_mode_enabled: bool,
    /// `lockedMultiSelections`: the groups a lock of several elements made
    /// (`actions::lock`), so they unlock as one.
    pub locked_multi_selections: std::collections::BTreeSet<String>,
}

impl Default for ExportedAppState {
    fn default() -> Self {
        ExportedAppState { view_background_color: COLOR_WHITE.into(), grid_size: DEFAULT_GRID_SIZE, grid_step: DEFAULT_GRID_STEP as f64, grid_mode_enabled: false, locked_multi_selections: Default::default() }
    }
}
