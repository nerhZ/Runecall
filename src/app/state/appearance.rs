//! appearance substate for AppState.

use crate::app::AppearanceField;
use rune::TextEdit;

/// Appearance drafts, edit flags, and Aero backdrop state.
pub struct AppearanceState {
    pub opacity_draft: TextEdit,
    pub font_scale_draft: TextEdit,
    pub(crate) edit_field: Option<AppearanceField>,
    pub(crate) replace_pending: bool,
    pub(crate) select_all_pending: bool,
    /// Shader readiness and `Live<f32>` animation clock for the Frutiger Aero backdrop theme.
    pub aero: crate::aero::AeroBackdropState,
    /// Snapshot-fixture hook: renders an unclipped raw Aero generator scene when not `None`.
    pub raw_scene: crate::aero::AeroRawScene,
}
