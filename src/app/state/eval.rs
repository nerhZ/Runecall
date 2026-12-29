//! eval substate for AppState.

use super::super::*;

/// Evaluation caches, live evaluation state, and evaluation settings drafts.
pub struct EvalState {
    pub calc_error: Option<String>,
    pub currency: crate::eval::CurrencyRates,
    pub history: crate::eval::EvalHistory,
    pub locale: crate::eval::LocaleFormat,
    pub live: Option<crate::eval::EvaluationResult>,
    pub live_intent: Option<crate::eval::live::LiveIntent>,
    pub live_intent_active: bool,
    pub live_generation: u64,
    pub(in crate::app) live_service: Option<crate::eval::live::LiveEvalService>,
    pub rem_base_draft: TextEdit,
    pub currency_draft: TextEdit,
    pub locale_draft: TextEdit,
    pub tz_draft: TextEdit,
    pub location_draft: TextEdit,
}
