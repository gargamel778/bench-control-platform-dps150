//! The oscilloscope page of the new interface.

use super::controls::Edit;

/// The tabs of the inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    #[default]
    Screen,
    Export,
    Device,
}

/// Session state of the oscilloscope page. Not saved. Later tasks add fields.
#[derive(Debug, Default)]
pub struct ScopeUi {
    #[allow(dead_code)] // until Task 11
    pub tab: InspectorTab,
    #[allow(dead_code)] // until Task 5
    pub drawer_open: bool,
    /// The value being typed, if any.
    #[allow(dead_code)] // until Task 6
    pub edit: Option<Edit>,
}
