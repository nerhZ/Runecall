//! Runtime-driven UI tests plus state-level checks against real Rune layout.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use rune::{Env, Key, KeyEvent, Mods, Runtime};

use crate::app::ScriptRunStatus;
use crate::app::{AppState, EscLayer, StateInit, StatePaths};
use crate::clipboard::ClipboardStore;
use crate::fixtures;
use crate::model::{
    Catalog, ClipKind, CommandEntry, LaunchTarget, LocalPrefs, Modal, NewEntryKind, NoticeTone,
    PanelAction, Quicklink, RowKind, Scope, ScriptOutputMode, Settings, SubView, WindowEntry,
};
use crate::platform::ScriptRunResult;
use crate::platform::UiHost;
use crate::platform::fake::FakeHost;
use crate::theme;
use crate::usage::Usage;
use crate::view;

mod action_panel;
mod backup_and_onboarding;
mod builders;
mod clipboard;
mod commands_and_converters;
mod concise_audit;
mod emoji;
mod files;
mod fixtures_and_timers;
mod focus_and_keyboard;
mod generators;
mod harness;
mod hotkeys_and_appearance;
mod launch_search;
mod library_and_tools;
mod live_eval;
mod navigation_audit;
mod plugin_actions;
mod plugin_builders;
mod plugin_focus;
mod plugin_keywords;
mod plugin_marketplace;
mod plugin_navigation;
mod plugin_permissions;
mod plugin_routing;
mod plugin_runtime;
mod plugin_settings;
mod plugin_updates;
mod plugin_views;
mod settings;
mod settings_keyboard;
mod startup;
mod system_controls;
mod updates_and_modals;
mod visual;
mod weather;

use builders::*;
use harness::*;
use plugin_builders::*;
