//! Editor actions: the element logic of Excalidraw `packages/excalidraw/actions/*`
//! @ 3a317b5, one function per action. The app wires menus, shortcuts and the
//! properties panel to them (`shortcuts.ts`, `manager.tsx`, the panel
//! components are the app's).
//!
//! Each action takes the scene's elements (deleted included, z-order) and the
//! app state, and returns an `ActionResult` (upstream's `ActionResult`):
//! the next elements, the next app state, and how history captures it
//! (`captureUpdate`). `None` keeps what was there. Submodules group them by
//! the upstream file; everything is re-exported here.

use super::app_state::AppState;
use super::history::CaptureUpdateAction;
use super::types::Element;

/// `ActionResult`.
#[derive(Clone, Debug)]
pub struct ActionResult {
    pub elements: Option<Vec<Element>>,
    pub app_state: Option<AppState>,
    pub capture_update: CaptureUpdateAction,
}

impl ActionResult {
    pub fn new(elements: Option<Vec<Element>>, app_state: Option<AppState>, capture_update: CaptureUpdateAction) -> Self { ActionResult { elements, app_state, capture_update } }
    /// Nothing changed (`{ captureUpdate: EVENTUALLY }` / `false` upstream).
    pub fn none() -> Self { ActionResult { elements: None, app_state: None, capture_update: CaptureUpdateAction::Eventually } }
}

/// `updateActiveTool(appState, { type })`: switch tools, keeping the lock
/// and the tool to go back to.
pub fn update_active_tool(a: &AppState, ty: super::app_state::ToolType) -> super::app_state::ActiveTool {
    super::app_state::ActiveTool { ty, from_selection: false, ..a.active_tool.clone() }
}

mod delete;
pub use delete::*;
mod align;
pub use align::*;
mod duplicate;
pub use duplicate::*;
mod group;
pub use group::*;
mod lock;
pub use lock::*;
mod zindex;
pub use zindex::*;
mod properties;
pub use properties::*;
mod styles;
pub use styles::*;
mod select;
pub use select::*;
mod flip;
pub use flip::*;
mod canvas;
pub use canvas::*;
mod frame;
pub use frame::*;
mod wrap;
pub use wrap::*;
