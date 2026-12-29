//! Pure Rune view: compact command deck with dashboard, view breadcrumb, virtualised rows,
//! split clipboard preview, Action Panel, settings sub-views, modal, and footer.

use std::borrow::Cow;
use std::cell::Cell;
use std::num::NonZeroU8;
use std::sync::OnceLock;

use rune::{
    Align, Color, Cx, El, ElementShader, FocusGroupAxis, GrowthSpec, Key, KeyEvent, Link,
    RenderTier, ScrollPos, ScrollSpec, ShaderSpec, ShaderStatus, Span, SpanFamily, Spring,
    SpringPair, SurfaceFit, SystemMaterial, TextEdit, Transition, Tx, col, el, row, text,
    text_input,
};

use crate::app::{AppState, ListEntry};
use crate::eval::live::weather;
use crate::file_index;
use crate::file_preview::FilePreviewContent;
use crate::model::{
    Action, BuiltinAction, ClipEntry, ClipKind, LaunchTarget, Modal, NewEntryKind, NoticeTone,
    ResultRow, RowKind, Scope, SubView,
};
use crate::theme::{
    self, CALC_CARD_HEIGHT, CARD_RADIUS, ENTRANCE_FADE, ENTRANCE_LIFT, ENTRANCE_RISE,
    FOOTER_HEIGHT, HEADER_HEIGHT, ICON_SIZE, PANEL_INSET, PANEL_WIDTH, ROW_HEIGHT, SECTION_HEIGHT,
    SPLIT_LIST_WIDTH, WINDOW_SIZE,
};

mod action_drawer;
mod body;
mod chrome;
mod clipboard_preview;
mod emoji;
mod empty_state;
mod hidden_pinned;
mod markdown;
mod results;
mod settings;
mod subviews;
mod weather_view;

pub use action_drawer::action_glow_shader_spec;
pub(crate) use action_drawer::{ActionGlowEnv, action_glow_layer_with_key};
use action_drawer::{
    action_drawer_overlay, action_glow_env, footer_actions_button, plugin_footer_actions_button,
    row_action_cue,
};
pub use body::content_overflows;
pub(crate) use body::list_scroll_metrics;
use body::{body, list_scrollbar};
pub use chrome::placeholder_for;
use chrome::{
    TOOL_ICON_SIZE, header, issue_banners, notice_strip, plugin_permission_update_banner,
    quicklink_arg_bar, row_enter_anim, scope_icon, search_status_wake, text_glow,
};
pub(crate) use chrome::{enter_anim, scroll_fade_wrap, tab_enter_anim};
use clipboard_preview::{clipboard_preview, color_rgb};
use emoji::{emoji_dropdown_overlay, emoji_footer, emoji_picker_view};
use empty_state::empty_state;
use hidden_pinned::hidden_pinned_view;
pub(crate) use markdown::markdown_view;
use results::{
    alias_badge, clip_filter_bar, eval_token_spans, list_entry_el, row_clip, srgba_to_color,
    weather_icon_color,
};
pub(crate) use settings::file_drive_key;
pub use settings::settings_window_view;
use settings::{small_button, subview_title};
use subviews::subview_body;
use weather_view::{weather_attribution, weather_data_attribution, weather_unit_bar, weather_view};

pub const QUERY_KEY: &str = "query";
/// Extra breathing room at the end of scrollable surfaces so the bottom fade mask never sits on
/// the last interactive row or its label. Pair with `scroll_margin` on the same viewport.
const SCROLL_END_PAD: f32 = crate::app::SCROLL_END_PAD;

thread_local! {
    static REDUCED_MOTION: Cell<bool> = const { Cell::new(false) };
}

struct MotionGuard(bool);

impl MotionGuard {
    fn enter(reduced: bool) -> Self {
        let prev = REDUCED_MOTION.replace(reduced);
        Self(prev)
    }
}

impl Drop for MotionGuard {
    fn drop(&mut self) {
        REDUCED_MOTION.set(self.0);
    }
}

fn reduced_motion() -> bool {
    REDUCED_MOTION.get()
}

pub(crate) fn spring_or_none(s: Spring) -> Spring {
    if reduced_motion() { Spring::NONE } else { s }
}

/// Input handler installed on the search field.
pub fn on_query_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    s.handle_query_key(ev, tx)
}

/// Input handler installed on the Action Panel filter field.
pub fn on_panel_filter_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    s.handle_panel_filter_key(ev, tx)
}

/// Root view function passed to `AppSpec`.
pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let _motion_guard = MotionGuard::enter(s.settings.reduced_motion);
    // Keyboard-first menus: Return activates the focused control like a click, and every
    // focusable control uses the theme accent ring unless it draws its own highlight.
    cx.press_on_return();
    cx.focus_ring(2.0, 1.0, theme::accent());
    if !s.visible {
        if s.settings_window_open && (s.settings_window.is_none() || rune::is_headless()) {
            return settings_window_view(s, cx);
        }
        return el().key("root").w_full().h_full();
    }
    match s.aero_raw_scene {
        crate::aero::AeroRawScene::None => {}
        crate::aero::AeroRawScene::Base => {
            return row()
                .key("root")
                .w_full()
                .h_full()
                .child(crate::aero::backdrop_base_raw());
        }
        crate::aero::AeroRawScene::FirstFrame => {
            return row()
                .key("root")
                .w_full()
                .h_full()
                .child(crate::aero::backdrop_raw());
        }
    }

    let lift = if s.entered || s.settings.reduced_motion {
        0.0
    } else {
        ENTRANCE_LIFT
    };
    let opacity = if s.entered || s.settings.reduced_motion {
        1.0
    } else {
        0.0
    };
    let stationary_weather = s.subview == Some(SubView::Weather) && s.weather_stationary;
    let card_motion = if stationary_weather {
        Spring::NONE
    } else {
        spring_or_none(Spring::new(0.22, 0.0))
    };
    let entrance_motion = if stationary_weather {
        Spring::NONE
    } else {
        spring_or_none(ENTRANCE_RISE)
    };
    let fade_motion = if stationary_weather {
        Spring::NONE
    } else {
        spring_or_none(ENTRANCE_FADE)
    };

    let render_tier = cx.render_tier();
    let glow_env = action_glow_env(cx);
    let gpu_spinner = !reduced_motion()
        && !rune::is_headless()
        && render_tier != Some(RenderTier::SoftwareCpu)
        && cx.shader_status(&crate::ui_icons::spinner_shader_spec()) != ShaderStatus::Failed;

    let content = col()
        .key("content")
        .w_full()
        .h_full()
        .radius(CARD_RADIUS)
        .continuous_corners()
        .clip_rounded(CARD_RADIUS)
        .child(header(s))
        .children(quicklink_arg_bar(s))
        .child(search_status_wake(s))
        .child(el().h(1.0).w_full().fill(theme::border_faint()))
        .children(issue_banners(s))
        .children(plugin_permission_update_banner(s))
        .child(body(s, gpu_spinner))
        .children(notice_strip(s.notice.as_ref()))
        .child(el().h(1.0).w_full().fill(theme::border_faint()))
        .child(footer(s, glow_env));

    let animated_backdrop = theme::animated_backdrop_enabled();
    let mut card = col()
        .key("card")
        .w_full()
        .h_full()
        .radius(CARD_RADIUS)
        .continuous_corners();
    if theme::acrylic_enabled() {
        card = card.system_material(SystemMaterial::Popover);
    }
    let mut card = card
        .fill(if animated_backdrop {
            Color::TRANSPARENT
        } else {
            theme::panel_tint()
        })
        .border(1.0, theme::border_soft())
        .motion(card_motion)
        .offset(0.0, lift)
        .offset_motion(entrance_motion)
        .opacity(opacity)
        .opacity_motion(fade_motion);
    if animated_backdrop {
        let shader_status = cx.shader_status(&crate::aero::shader_spec());
        card = card.child(crate::aero::backdrop(
            &s.aero,
            s.settings.reduced_motion,
            shader_status,
            render_tier,
        ));
    }
    let card = card.child(content);

    let mut root = row()
        .key("root")
        .w_full()
        .h_full()
        .padding(PANEL_INSET)
        .child(card);
    if s.render_launcher_modal()
        && let Some(modal) = modal_overlay(s, glow_env)
    {
        root = root.child(modal);
    }
    if let Some(dropdown) = emoji_dropdown_overlay(s) {
        root = root.child(dropdown);
    }
    if let Some(modal) = crate::plugin_view::plugin_confirm_overlay(s) {
        root = root.child(modal);
    }
    root
}

// ---- Footer ----------------------------------------------------------------------------------

fn footer_keycap(key: &str) -> El {
    row()
        .h(18.0)
        .px(5.0)
        .radius(4.0)
        .center()
        .fill(theme::surface_raised())
        .border(
            1.0,
            if theme::theme_is_light() {
                // selection_border alone measures ~1.8-2.0:1 on light panels; mix toward ink so
                // the keycap shape stays visible.
                theme::mix(theme::selection_border(), theme::ink(), 0.45)
            } else {
                theme::selection_border()
            },
        )
        .child(
            text(key.to_owned())
                .font(theme::style(9.5, 650.0))
                .color(theme::keycap_text()),
        )
}

fn footer_hint_choices(keys: &[&str], label: &str) -> El {
    let mut keys_row = row().gap(3.0).center_y();
    for (index, key) in keys.iter().enumerate() {
        if index > 0 {
            keys_row = keys_row.child(
                text("/")
                    .font(theme::style(9.5, 600.0))
                    .color(theme::faint()),
            );
        }
        keys_row = keys_row.child(footer_keycap(key));
    }
    row().gap(4.0).center_y().child(keys_row).child(
        text(label.to_owned())
            .font(theme::style(10.5, 500.0))
            .color(theme::muted()),
    )
}

fn footer_hint(key: &str, label: &str) -> El {
    footer_hint_choices(&[key], label)
}

fn esc_label(s: &AppState) -> &'static str {
    match s.esc_layer() {
        crate::app::EscLayer::Modal => "Cancel",
        crate::app::EscLayer::ActionPanel => "Close panel",
        crate::app::EscLayer::PluginConfirm => "Cancel",
        crate::app::EscLayer::PluginActionPanel => "Close panel",
        crate::app::EscLayer::PluginSplitDetail => "Back",
        crate::app::EscLayer::PluginQuery => "Clear",
        crate::app::EscLayer::PluginPop => "Back",
        crate::app::EscLayer::PluginExit => "Back",
        crate::app::EscLayer::EmojiMenu => "Close menu",
        crate::app::EscLayer::SubView => "Back",
        crate::app::EscLayer::ClipFilter => "All types",
        crate::app::EscLayer::Scope => "Back",
        crate::app::EscLayer::Query => "Clear",
        crate::app::EscLayer::Hide => "Hide",
        crate::app::EscLayer::None => "",
    }
}

fn contextual_footer_shortcuts(s: &AppState) -> Vec<(&'static str, &'static str)> {
    use crate::model::PanelAction;
    let mut out = Vec::new();
    let push_unique =
        |list: &mut Vec<(&'static str, &'static str)>, key: &'static str, label: &'static str| {
            if list.len() < 2 && !list.iter().any(|(existing, _)| *existing == key) {
                list.push((key, label));
            }
        };
    if s.selected_row()
        .is_some_and(|row| matches!(row.kind, RowKind::Clipboard | RowKind::Snippet))
    {
        push_unique(&mut out, "Ctrl+Enter", "Copy");
    }
    let priority = [
        PanelAction::OpenFileLocation,
        PanelAction::CopyPath,
        PanelAction::CopyOcrText,
        PanelAction::OpenInTerminal,
        PanelAction::TogglePin,
        PanelAction::DeleteClipboard,
    ];
    for action in priority {
        if out.len() >= 2 {
            break;
        }
        if !s.panel_actions.contains(&action) {
            continue;
        }
        let Some(shortcut) = action.shortcut_label() else {
            continue;
        };
        let label = match action {
            PanelAction::OpenFileLocation => "Location",
            PanelAction::CopyPath => "Copy Path",
            PanelAction::CopyOcrText => "Copy Text",
            PanelAction::OpenInTerminal => "Terminal",
            PanelAction::TogglePin => {
                if s.selected_row().is_some_and(|row| row.pinned) {
                    "Unpin"
                } else {
                    "Pin"
                }
            }
            PanelAction::DeleteClipboard => "Remove",
            _ => continue,
        };
        push_unique(&mut out, shortcut, label);
    }
    out
}

/// Root view for the detached log/text preview window.
pub fn file_preview_window_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let _motion_guard = MotionGuard::enter(s.settings.reduced_motion);
    cx.press_on_return();
    cx.focus_ring(2.0, 1.0, theme::accent());
    let preview = s.file_preview.as_ref();
    let fallback_name = s
        .selected_preview_path()
        .and_then(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "Preview".to_owned());
    let (title, kind, meta) = match preview {
        Some(preview) => {
            let kind = match &preview.content {
                FilePreviewContent::Text { .. } => preview_text_kind(&preview.name),
                FilePreviewContent::Image { .. } => "Image",
                FilePreviewContent::Folder { .. } => "Folder",
                FilePreviewContent::Binary => "File",
                FilePreviewContent::Unavailable(_) => "Unavailable",
            };
            let modified = preview.modified.as_deref().unwrap_or("unknown time");
            (
                preview.name.clone(),
                kind,
                format!(
                    "{kind} · {} · {modified}",
                    crate::path_browse::format_size(preview.size)
                ),
            )
        }
        None => (fallback_name, "Text", "Loading preview…".to_owned()),
    };
    let header = col()
        .key("preview-window-header")
        .w_full()
        .padding(20.0)
        .pb(14.0)
        .gap(3.0)
        .window_drag()
        .child(
            text(title)
                .font(theme::style(21.0, 650.0))
                .color(theme::ink())
                .truncate(),
        )
        .child(
            text(meta)
                .font(theme::style(10.5, 500.0))
                .color(theme::muted()),
        );
    let body = match preview {
        Some(preview) => match &preview.content {
            FilePreviewContent::Text {
                text: preview_text,
                truncated,
            } => preview_window_text(s, kind, preview_text, *truncated),
            FilePreviewContent::Image {
                width,
                height,
                pixels,
            } => preview_window_image(*width, *height, pixels.as_ref()),
            FilePreviewContent::Folder { entries, truncated } => preview_window_placeholder(
                "weather-folder",
                "▤",
                &match entries {
                    Some(entries) => format!(
                        "Folder · {entries}{} visible {}",
                        if *truncated { "+" } else { "" },
                        if *entries == 1 { "item" } else { "items" }
                    ),
                    None => "Folder".to_owned(),
                },
            ),
            FilePreviewContent::Binary => preview_window_placeholder(
                "preview-binary",
                "▤",
                "No text preview available for this file",
            ),
            FilePreviewContent::Unavailable(err) => {
                preview_window_placeholder("preview-unavailable", "?", err)
            }
        },
        None => preview_window_placeholder("preview-loading", "▤", "Loading preview…"),
    };
    let footer = row()
        .key("preview-window-footer")
        .w_full()
        .h(38.0)
        .px(20.0)
        .gap(10.0)
        .center_y()
        .child(
            text(kind)
                .font(theme::style(9.5, 600.0))
                .color(theme::faint()),
        )
        .child(el().grow(1.0))
        .child(footer_hint("Space / Esc", "Close"))
        .child(footer_hint(
            "Ctrl+Y",
            if s.preview_window_wrap {
                "No wrap"
            } else {
                "Wrap"
            },
        ))
        .child(footer_hint("↑↓ PgUp PgDn", "Scroll"));
    col()
        .key("preview-window-card")
        .w_full()
        .h_full()
        .radius(16.0)
        .clip_rounded(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .child(header)
        .child(el().h(1.0).w_full().fill(theme::border_faint()))
        .child(body)
        .child(el().h(1.0).w_full().fill(theme::border_faint()))
        .child(footer)
}

fn preview_text_kind(name: &str) -> &'static str {
    let ext = std::path::Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "log" => "Log",
        "md" | "markdown" => "Markdown",
        "json" | "jsonc" => "JSON",
        "xml" | "xaml" | "svg" => "XML",
        "csv" | "tsv" => "CSV",
        "toml" | "yaml" | "yml" | "ini" | "cfg" | "conf" => "Config",
        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "java" | "c" | "h" | "cpp" | "hpp"
        | "cs" | "rb" | "php" | "sh" | "ps1" | "bat" | "cmd" | "sql" => "Code",
        _ => "Text",
    }
}

fn preview_window_text(
    s: &AppState,
    kind: &'static str,
    preview_text: &str,
    truncated: bool,
) -> El {
    let is_code = crate::model::looks_like_code(preview_text)
        || matches!(kind, "Log" | "Code" | "JSON" | "XML" | "CSV" | "Config");
    let mut body = text(preview_text.to_owned()).color(theme::ink());
    body = if is_code {
        body.font(theme::style(12.0, 450.0).lh(18.5))
            .span_family(0..preview_text.len(), SpanFamily::Mono)
            .mono_tab_columns(NonZeroU8::new(4).unwrap_or(NonZeroU8::MIN))
    } else {
        body.font(theme::style(12.0, 450.0).lh(19.0))
    };
    if s.preview_window_wrap {
        body = body.wrap();
    }
    let inner = if s.preview_window_wrap {
        col().w_full().padding(16.0).child(body)
    } else {
        col().padding(16.0).child(body)
    };
    let scroll = if s.preview_window_wrap {
        col()
            .key("preview-window-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .scroll_margin(8.0)
    } else {
        col()
            .key("preview-window-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll_xy()
            .scroll_x_wheel(true)
    };
    let scroll = scroll
        .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
            s.update_preview_window_scroll(pos.offset[1], pos.max[1], pos.viewport[1]);
            tx.live_only();
        })
        .child(inner);
    let mut wrap = col()
        .key("preview-window-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(14.0)
        .pt(12.0)
        .pb(12.0)
        .child(
            col()
                .w_full()
                .h_full()
                .radius(10.0)
                .clip_rounded(10.0)
                .fill(theme::preview_fill())
                .border(1.0, theme::border_faint())
                .child(scroll),
        );
    if truncated {
        wrap = wrap.child(
            text("Preview truncated - open the file to see the rest.")
                .font(theme::style(10.0, 500.0))
                .color(theme::faint())
                .pt(6.0),
        );
    }
    wrap
}

fn preview_window_image(width: u32, height: u32, pixels: Option<&rune::Pixels>) -> El {
    let area = if let Some(pixels) = pixels {
        el().key("preview-window-image")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .radius(10.0)
            .clip_rounded(10.0)
            .fill(theme::media_fill())
            .border(1.0, theme::border_faint())
            .padding(12.0)
            .child(
                el().w_full()
                    .h_full()
                    .radius(6.0)
                    .clip_rounded(6.0)
                    .pixels_fit(pixels, SurfaceFit::Fit),
            )
    } else {
        preview_window_placeholder(
            "preview-window-image-placeholder",
            "▧",
            "Image preview unavailable",
        )
    };
    col()
        .key("preview-window-image-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(14.0)
        .gap(6.0)
        .child(area)
        .children((width > 0 && height > 0).then(|| {
            text(format!("{width} × {height} px"))
                .font(theme::style(10.5, 600.0))
                .color(theme::muted())
        }))
}

fn preview_window_placeholder(key: &'static str, glyph: &'static str, message: &str) -> El {
    col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(8.0)
        .child(
            text(glyph)
                .font(theme::style(28.0, 600.0))
                .color(theme::cyan()),
        )
        .child(
            text(message.to_owned())
                .font(theme::style(11.5, 500.0))
                .color(theme::muted())
                .wrap()
                .align(Align::Center),
        )
}

fn footer(s: &AppState, glow: ActionGlowEnv) -> El {
    if s.scope == Scope::Emoji && s.subview.is_none() && !s.panel_open {
        return emoji_footer(s);
    }
    let mut hints = row().key("footer-hints").gap(8.0).center_y();
    let mut right = row().key("footer-right").gap(8.0).center_y().shrink_by(0.0);
    if s.panel_open {
        hints = hints
            .child(footer_hint("Type", "Filter"))
            .child(footer_hint("↑↓", "Select"))
            .child(footer_hint("Enter", "Run"))
            .child(footer_hint("← / Esc", "Back"));
    } else if s.subview.is_some() {
        if s.subview == Some(SubView::ScriptOutput) {
            let running = s
                .script_view
                .as_ref()
                .is_some_and(|view| view.status.is_running());
            hints = hints
                .child(footer_hint(
                    "Esc",
                    if running { "Cancel & close" } else { "Back" },
                ))
                .child(footer_hint_choices(&["Tab", "Shift+Tab"], "Select"))
                .child(footer_hint("Enter", "Activate"));
        } else if s.subview == Some(SubView::ScreenOcr) {
            hints = hints.child(footer_hint("Esc", "Back"));
            if matches!(
                s.screen_ocr,
                Some(crate::screen_ocr::ScreenOcrOutcome::Text(_))
            ) {
                if s.query.focused {
                    hints = hints
                        .child(footer_hint("Enter", "Copy & close"))
                        .child(footer_hint("Ctrl+Enter", "Copy & keep open"))
                        .child(footer_hint_choices(&["Tab", "Shift+Tab"], "Actions"));
                } else {
                    hints = hints
                        .child(footer_hint_choices(&["Tab", "Shift+Tab"], "Select"))
                        .child(footer_hint("Enter", "Activate"))
                        .child(footer_hint("Ctrl+Enter", "Copy & keep open"));
                }
            } else {
                hints = hints
                    .child(footer_hint_choices(&["Tab", "Shift+Tab"], "Actions"))
                    .child(footer_hint("Enter", "Activate"));
            }
        } else if s.subview == Some(SubView::ColorPalette) {
            hints = hints
                .child(footer_hint("Esc", "Back"))
                .child(footer_hint("↑↓←→", "Select"))
                .child(footer_hint_choices(&["Enter", "Space"], "Copy hex"));
        } else if s.subview == Some(SubView::Weather) {
            let loading = s
                .weather_inflight
                .contains(&s.weather_inflight_key_selected());
            hints = hints
                .child(weather_attribution(loading))
                .child(footer_hint("Tab", "Units"));
            if s.weather_search_active() {
                hints = hints
                    .child(footer_hint("Esc", "Clear"))
                    .child(footer_hint("↑↓", "Select"))
                    .child(footer_hint("Enter", "Select city"));
            } else {
                hints = hints.child(footer_hint("Esc", "Back"));
            }
            right = right.child(weather_data_attribution());
        } else if s.subview == Some(SubView::Plugin) {
            let plugin = s.plugin_view.as_ref();
            let top = plugin.and_then(|view| view.top());
            let is_grid = top.is_some_and(|entry| {
                matches!(entry.view, runecall_plugin_proto::ui::View::Grid(_))
            });
            let is_list = top.is_some_and(|entry| {
                matches!(entry.view, runecall_plugin_proto::ui::View::List(_))
            });
            let is_form = top.is_some_and(|entry| {
                matches!(entry.view, runecall_plugin_proto::ui::View::Form(_))
            });
            let is_detail = top.is_some_and(|entry| {
                matches!(entry.view, runecall_plugin_proto::ui::View::Detail(_))
            });
            let detail_has_meta = top.is_some_and(|entry| {
                matches!(
                    &entry.view,
                    runecall_plugin_proto::ui::View::Detail(detail)
                        if !detail.content.metadata.is_empty()
                )
            });
            let has_filter_tabs = top.is_some_and(|entry| match &entry.view {
                runecall_plugin_proto::ui::View::List(list) => list
                    .filter_dropdown
                    .as_ref()
                    .is_some_and(|filter| filter.options.len() > 1),
                runecall_plugin_proto::ui::View::Grid(grid) => grid
                    .filter_dropdown
                    .as_ref()
                    .is_some_and(|filter| filter.options.len() > 1),
                runecall_plugin_proto::ui::View::Detail(_)
                | runecall_plugin_proto::ui::View::Form(_) => false,
            });
            // Left: default framework navigation hints.
            let split_focused = top.is_some_and(|entry| entry.split_detail_focused);
            hints = hints.child(footer_hint("Esc", "Back"));
            if is_grid {
                hints = hints.child(footer_hint("Arrows", "Select"));
            } else if is_list && split_focused {
                hints = hints
                    .child(footer_hint("Up/Down", "Scroll"))
                    .child(footer_hint("Left", "List"));
            } else if is_list {
                hints = hints.child(footer_hint("Up/Down", "Select"));
                if top.is_some_and(|entry| entry.showing_detail) {
                    hints = hints.child(footer_hint("Right", "Pane"));
                }
            } else if is_form {
                hints = hints.child(footer_hint("Tab", "Next field"));
            } else if is_detail {
                hints = hints.child(footer_hint("↑↓", "Scroll"));
                if detail_has_meta {
                    hints = hints.child(footer_hint("←→", "Pane"));
                }
            }
            if has_filter_tabs {
                hints = hints.child(footer_hint_choices(&["Tab", "Shift+Tab"], "Tabs"));
            }
            // Right: plugin-defined actions and the animated Actions button.
            if !is_form {
                let primary_label = plugin
                    .and_then(|view| view.primary_action())
                    .map(|action| action.title)
                    .map(|title| title.trim().to_owned())
                    .filter(|title| !title.is_empty() && title.chars().count() <= 22)
                    .unwrap_or_else(|| "Open".to_owned());
                right = right.child(
                    el().key(format!("footer-plugin-enter-{primary_label}"))
                        .transition(enter_anim(0.0, 4.0))
                        .child(footer_hint("Enter", &primary_label)),
                );
            }
            if let Some(secondary_label) = plugin
                .and_then(|view| view.secondary_action())
                .map(|action| action.title)
                .map(|title| title.trim().to_owned())
                .filter(|title| !title.is_empty())
                .map(|title| {
                    if title.chars().count() <= 22 {
                        title
                    } else {
                        "Action".to_owned()
                    }
                })
            {
                right = right.child(
                    el().key(format!("footer-plugin-secondary-{secondary_label}"))
                        .transition(enter_anim(0.0, 4.0))
                        .child(footer_hint("Ctrl+Enter", &secondary_label)),
                );
            }
            // Opt-in footer hints (Action::footer_hint): actions beyond the
            // primary/secondary pair that carry a shortcut can ask to be
            // shown here, capped so the bar never overflows.
            if !is_form {
                let mut shown = 0;
                for row in plugin
                    .map_or_else(Vec::new, |view| view.flattened_actions())
                    .into_iter()
                    .skip(2)
                {
                    if shown >= 2 {
                        break;
                    }
                    let action = row.action;
                    if !action.footer_hint {
                        continue;
                    }
                    let Some(shortcut) = action
                        .shortcut
                        .as_deref()
                        .map(str::trim)
                        .filter(|shortcut| !shortcut.is_empty())
                    else {
                        continue;
                    };
                    let title = action.title.trim();
                    if title.is_empty() || title.chars().count() > 22 {
                        continue;
                    }
                    right = right.child(
                        el().key(format!("footer-plugin-hint-{}", action.id))
                            .transition(enter_anim(0.0, 4.0))
                            .child(footer_hint(shortcut, title)),
                    );
                    shown += 1;
                }
            }
            let action_count = plugin.map_or(0, |view| view.flattened_actions().len());
            if action_count > 0 {
                right = right.child(plugin_footer_actions_button(action_count, glow));
            }
        } else {
            hints = hints
                .child(footer_hint("Esc", "Back"))
                .child(footer_hint("↑↓", "Select"))
                .child(footer_hint("Enter", "Activate"));
        }
    } else {
        let weather_card = s.selected_weather_card()
            && !s
                .selected_row()
                .is_some_and(|row| row.eval.as_ref().is_some_and(|eval| eval.is_loading()));
        let enter_label = if weather_card {
            "View Weather"
        } else {
            s.selected_row().map_or("Open", ResultRow::enter_hint)
        };
        let has_sections = s
            .entries
            .iter()
            .filter(|entry| matches!(entry, ListEntry::Header { .. }))
            .count()
            >= 2;
        hints = hints.child(
            el().key(format!("footer-enter-{enter_label}"))
                .transition(enter_anim(0.0, 4.0))
                .child(footer_hint("Enter", enter_label)),
        );
        if s.selected_preview_path().is_some() && !s.preview_window_open {
            hints = hints.child(
                el().key("footer-preview")
                    .child(footer_hint("Ctrl+Enter", "Preview")),
            );
        }
        for (shortcut, label) in contextual_footer_shortcuts(s) {
            hints = hints.child(
                el().key(format!("footer-ctx-{shortcut}"))
                    .child(footer_hint(shortcut, label)),
            );
        }
        if weather_card {
            hints = hints.child(footer_hint("Space", "Open weather"));
        }
        if has_sections {
            hints = hints.child(
                el().key("footer-alt-section")
                    .child(footer_hint("Alt+↑↓", "Section")),
            );
        }
        if s.scope == Scope::Clipboard {
            hints = hints.child(footer_hint("Ctrl+T", "Filter"));
        }
        if s.selected_row().is_some_and(|row| {
            matches!(
                row.action,
                Action::OpenFile { .. } | Action::BrowseFolder { .. }
            )
        }) && crate::path_browse::parse_path_query(&s.query.text).is_some()
        {
            hints = hints.child(footer_hint("Ctrl+Space", "Select"));
        }
        if s.path_browsing {
            let folder_selected = s
                .selected_row()
                .is_some_and(|row| matches!(row.action, Action::BrowseFolder { .. }));
            if folder_selected {
                hints = hints.child(footer_hint_choices(
                    &["Ctrl+Tab", "Ctrl+Shift+Tab"],
                    "Open / Parent",
                ));
            } else {
                hints = hints.child(footer_hint("Ctrl+Shift+Tab", "Parent"));
            }
        } else if s.invocation_context().is_some() {
            hints = hints.child(footer_hint_choices(&["Tab", "Shift+Tab"], "Args"));
        }
        let esc = esc_label(s);
        right = right.child(
            el().key(format!("footer-esc-{esc}"))
                .child(footer_hint("Esc", esc)),
        );
        if s.selected_row().is_some() && !s.panel_actions.is_empty() {
            right = right.child(footer_actions_button(s, "→", glow));
        }
    }

    let position = if s.results.is_empty() || s.subview.is_some() {
        String::new()
    } else if s.multi_selected.is_empty() {
        format!("{} / {}", s.selected + 1, s.results.len())
    } else {
        format!(
            "{} selected · {} / {}",
            s.multi_selected.len(),
            s.selected + 1,
            s.results.len()
        )
    };
    if !position.is_empty() {
        right = right.child(
            text(position)
                .key("footer-pos")
                .font(theme::style(10.5, 600.0))
                .color(theme::faint()),
        );
    }

    row()
        .key("footer")
        .w_full()
        .h(FOOTER_HEIGHT)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .fill(theme::footer_fill())
        .child(hints)
        .child(el().grow(1.0))
        .child(right)
}

// ---- Modal -----------------------------------------------------------------------------------

fn dialog_button(key: &'static str, label: &'static str, primary: bool) -> El {
    let fill = if primary {
        theme::alpha(theme::rose(), 0.26)
    } else {
        theme::veil(0.06)
    };
    let border = if primary {
        theme::alpha(theme::rose(), 0.52)
    } else {
        theme::border_soft()
    };
    let hover = if primary {
        theme::alpha(theme::rose(), 0.34)
    } else {
        theme::veil(0.11)
    };
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(fill)
        .border(1.0, border)
        .hover_fill(hover)
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .child(
            text(label)
                .font(theme::style(12.5, 600.0))
                .color(if primary {
                    theme::dialog_primary_text()
                } else {
                    theme::ink()
                }),
        )
}

fn confirm_dialog(
    key: &'static str,
    title: &str,
    body: &str,
    confirm_key: &'static str,
    confirm_label: &'static str,
    on_confirm: fn(&mut AppState, &mut Tx),
) -> El {
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let confirm = dialog_button(confirm_key, confirm_label, true)
        .autofocus()
        .default_button()
        .on_press(on_confirm);
    let dialog = col()
        .key(key)
        .role("dialog")
        .label(title.to_owned())
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(376.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(
                    el().size(30.0, 30.0)
                        .radius(9.0)
                        .fill(theme::alpha(theme::rose(), 0.2))
                        .border(1.0, theme::alpha(theme::rose(), 0.4))
                        .center()
                        .child(text("!").font(theme::style(15.0, 760.0)).color(theme::mix(
                            theme::rose(),
                            theme::ink(),
                            0.35,
                        ))),
                )
                .child(
                    text(title.to_owned())
                        .font(theme::style(17.0, 650.0))
                        .color(theme::ink()),
                ),
        )
        .child(
            text(body.to_owned())
                .font(theme::style(13.0, 450.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0))
                .child(cancel)
                .child(confirm),
        );

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn modal_overlay(s: &AppState, glow: ActionGlowEnv) -> Option<El> {
    match &s.modal {
        Modal::None => None,
        Modal::ClearClipboard => {
            let count = s.clipboard_count;
            let noun = if count == 1 { "entry" } else { "entries" };
            Some(confirm_dialog(
                "clear-dialog",
                "Clear clipboard history?",
                &format!("Remove all {count} saved clipboard {noun}? This cannot be undone."),
                "modal-clear",
                "Clear history",
                |s, tx| s.confirm_clear_clipboard(tx),
            ))
        }
        Modal::KillProcess { pid, name } => Some(confirm_dialog(
            "kill-dialog",
            "Kill process?",
            &format!(
                "Terminate {name} (PID {pid})? Unsaved work in that window may be lost. Protected or elevated processes cannot be terminated."
            ),
            "modal-kill",
            "Kill process",
            |s, tx| s.confirm_kill_process(tx),
        )),
        Modal::ConfirmUninstall { name, target } => {
            let body = if matches!(target, crate::model::LaunchTarget::PackagedApp { .. }) {
                if cfg!(target_os = "linux") {
                    format!(
                        "Uninstall \"{name}\"? Flatpak will remove this packaged app for your account. Save your work and close the app first."
                    )
                } else {
                    format!(
                        "Uninstall \"{name}\"? Windows will remove the packaged app for your account. Save your work and close the app first."
                    )
                }
            } else {
                format!(
                    "Uninstall \"{name}\"? This launches the app's own uninstaller. Save your work and close the app first."
                )
            };
            Some(confirm_dialog(
                "uninstall-dialog",
                "Uninstall app?",
                &body,
                "modal-uninstall",
                "Uninstall",
                |s, tx| s.confirm_uninstall_app(tx),
            ))
        }
        Modal::ConfirmSystem(action) => Some(confirm_dialog(
            "system-dialog",
            action.title(),
            action.confirm_body(),
            "modal-system-confirm",
            action.confirm_label(),
            |s, tx| s.confirm_system_action(tx),
        )),
        Modal::SetAlias { label, .. } => Some(alias_dialog(s, label)),
        Modal::SetViewKeyword { scope } => Some(view_keyword_dialog(s, *scope)),
        Modal::RenameFile { name, .. } => Some(rename_dialog(s, name)),
        Modal::CreateEntry { parent, kind } => Some(create_entry_dialog(s, parent, *kind)),
        Modal::MoveFile { paths, name } => Some(move_dialog(s, paths.len(), name)),
        Modal::SaveImage { .. } => Some(save_image_dialog(s)),
        Modal::Backup { mode } => Some(backup_dialog(s, *mode)),
        Modal::ConfirmImportBackup { source } => Some(confirm_dialog(
            "import-dialog",
            "Import backup?",
            &format!(
                "Replace settings, commands, and aliases from {}? Clipboard history and timers are not changed.",
                source.display()
            ),
            "modal-import",
            "Import",
            |s, tx| s.confirm_import_backup(tx),
        )),
        Modal::ConfirmRecycle { paths, name } => {
            let body = if cfg!(target_os = "linux") {
                if paths.len() == 1 {
                    format!("Move \"{name}\" to the Bin? You can restore it later from the Bin.")
                } else {
                    format!(
                        "Move {} items to the Bin? You can restore them later from the Bin.",
                        paths.len()
                    )
                }
            } else if paths.len() == 1 {
                format!(
                    "Move \"{name}\" to the Recycle Bin? You can restore it later from the Recycle Bin."
                )
            } else {
                format!(
                    "Move {} items to the Recycle Bin? You can restore them later from the Recycle Bin.",
                    paths.len()
                )
            };
            let title = if cfg!(target_os = "linux") {
                "Move to Bin?"
            } else {
                "Move to Recycle Bin?"
            };
            let btn = if cfg!(target_os = "linux") {
                "Move to Bin"
            } else {
                "Move to Recycle Bin"
            };
            Some(confirm_dialog(
                "recycle-dialog",
                title,
                &body,
                "modal-recycle",
                btn,
                |s, tx| s.confirm_recycle_path(tx),
            ))
        }
        Modal::Onboarding => Some(crate::onboarding::dialog(s, glow)),
        Modal::PatchNotes => Some(patch_notes_dialog()),
        Modal::MissingDependencies(prompt) => Some(dependency_dialog(prompt)),
    }
}

fn dependency_dialog(prompt: &crate::model::DependencyPrompt) -> El {
    let has_command = prompt.command.is_some();
    let mut tools_row = row().w_full().gap(6.0).flex_wrap();
    for tool in &prompt.tools {
        tools_row = tools_row.child(
            row()
                .h(23.0)
                .px(8.0)
                .radius(6.0)
                .center()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_faint())
                .child(
                    text(tool.clone())
                        .font(theme::style(10.5, 600.0))
                        .color(theme::ink()),
                ),
        );
    }

    let intro = if has_command {
        format!(
            "{} can't run on Linux until these tools are installed. Install them, then try again.",
            prompt.feature
        )
    } else {
        format!(
            "{} can't run on Linux until these tools are installed. Install them with your package manager, then try again.",
            prompt.feature
        )
    };

    let mut body = col()
        .w_full()
        .gap(12.0)
        .px(20.0)
        .pt(20.0)
        .pb(16.0)
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(
                    el().size(30.0, 30.0)
                        .radius(9.0)
                        .fill(theme::alpha(theme::accent(), 0.18))
                        .border(1.0, theme::alpha(theme::accent(), 0.44))
                        .center()
                        .child(
                            text("!")
                                .font(theme::style(15.0, 760.0))
                                .color(theme::accent_soft()),
                        ),
                )
                .child(
                    col()
                        .gap(1.0)
                        .child(
                            text("Install missing dependencies")
                                .font(theme::style(17.0, 650.0))
                                .color(theme::ink()),
                        )
                        .child(
                            text(prompt.feature.clone())
                                .font(theme::style(10.5, 450.0))
                                .color(theme::faint()),
                        ),
                ),
        )
        .child(
            text(intro)
                .font(theme::style(12.5, 450.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(
            text("MISSING TOOLS")
                .font(theme::style(9.0, 700.0))
                .color(theme::faint()),
        )
        .child(tools_row);

    if let Some(command) = &prompt.command {
        let cmd_len = command.len();
        body = body
            .child(
                text("INSTALL COMMAND")
                    .font(theme::style(9.0, 700.0))
                    .color(theme::faint()),
            )
            .child(
                col()
                    .key("dependency-command-box")
                    .w_full()
                    .padding(12.0)
                    .radius(10.0)
                    .fill(theme::inset_tint())
                    .border(1.0, theme::border_faint())
                    .child(
                        text(command.clone())
                            .font(theme::style(11.5, 480.0).lh(17.0))
                            .span_family(0..cmd_len, SpanFamily::Mono)
                            .color(theme::ink())
                            .wrap(),
                    ),
            );
    }

    let copy_label = if prompt.copied {
        "Copied"
    } else {
        "Copy command"
    };
    let copy_button = row()
        .key("dependency-copy")
        .role("button")
        .label(copy_label)
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(if prompt.copied {
            theme::alpha(theme::green(), 0.22)
        } else {
            theme::alpha(theme::prompt_green(), 0.18)
        })
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.28))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .autofocus()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.copy_dependency_command(tx))
        .child(
            text(copy_label)
                .font(theme::style(12.5, 600.0))
                .color(if prompt.copied {
                    theme::green_soft()
                } else {
                    theme::ink()
                }),
        );

    let mut close_button = row()
        .key("dependency-close")
        .role("button")
        .label("Close")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::veil(0.06))
        .border(1.0, theme::border_soft())
        .hover_fill(theme::veil(0.11))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return();
    if !has_command {
        // Without a detected package manager the only action is closing the modal.
        close_button = close_button.autofocus().default_button();
    }
    let close_button = close_button
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .child(
            text("Close")
                .font(theme::style(12.5, 600.0))
                .color(theme::ink()),
        );

    let mut actions = row().w_full().gap(8.0).center_y();
    if let Some(error) = &prompt.copy_error {
        actions = actions.child(
            text(format!("Could not copy: {error}"))
                .font(theme::style(10.5, 520.0))
                .color(theme::rose())
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        );
    } else if prompt.copied {
        actions = actions.child(
            text("Copied to clipboard")
                .font(theme::style(10.5, 540.0))
                .color(theme::green_soft())
                .grow(1.0),
        );
    } else {
        actions = actions.child(el().grow(1.0));
    }
    if has_command {
        actions = actions.child(copy_button);
    }
    actions = actions.child(close_button);
    body = body.child(actions);

    let mut footer_bar = row()
        .key("dependency-footer")
        .w_full()
        .h(FOOTER_HEIGHT)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .fill(theme::footer_fill());
    if has_command {
        footer_bar = footer_bar
            .child(footer_hint_choices(&["Enter", "Ctrl+C"], "Copy command"))
            .child(footer_hint_choices(&["Tab", "Shift+Tab"], "Move"))
            .child(footer_hint("Esc", "Close"));
    } else {
        footer_bar = footer_bar.child(footer_hint_choices(&["Enter", "Esc"], "Close"));
    }

    let dialog = col()
        .key("dependency-dialog")
        .role("dialog")
        .label("Install missing dependencies")
        .directional_focus()
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            s.handle_dependency_modal_shortcut(ev, tx)
        })
        .w(500.0)
        .radius(16.0)
        .clip_rounded(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(body)
        .child(el().w_full().h(1.0).fill(theme::border_faint()))
        .child(footer_bar);

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn patch_notes_dialog() -> El {
    use crate::patch_notes::PatchNotesBlock;

    let entries = crate::patch_notes::all();
    let current_version = crate::patch_notes::normalize_version(crate::model::APP_VERSION);
    let mut list = col().w_full().gap(10.0);
    if entries.is_empty() {
        list = list.child(
            text("No patch notes yet.")
                .font(theme::style(12.0, 480.0))
                .color(theme::muted()),
        );
    } else {
        for (index, entry) in entries.iter().enumerate() {
            let normalized = crate::patch_notes::normalize_version(&entry.version);
            let is_current = normalized == current_version;
            let version_label = if entry.is_unreleased() {
                "Unreleased".to_owned()
            } else {
                format!("v{normalized}")
            };
            let mut header = row().w_full().gap(8.0).center_y().child(
                text(version_label)
                    .font(theme::style(13.0, 680.0))
                    .color(theme::ink()),
            );
            if is_current {
                header = header.child(alias_badge("CURRENT"));
            } else if index == 0 {
                header = header.child(alias_badge("LATEST"));
            }
            let mut section = col()
                .key(format!("patch-notes-version-{}", normalized.to_lowercase()))
                .w_full()
                .gap(4.0)
                .child(header);
            for block in &entry.blocks {
                match block {
                    PatchNotesBlock::Heading(heading) => {
                        section = section.child(
                            text(heading.to_uppercase())
                                .font(theme::style(9.0, 700.0))
                                .color(theme::faint())
                                .pt(2.0),
                        );
                    }
                    PatchNotesBlock::Bullet(line) => {
                        section = section.child(
                            row()
                                .w_full()
                                .gap(7.0)
                                .child(
                                    text("•")
                                        .font(theme::style(11.0, 700.0))
                                        .color(theme::accent_soft()),
                                )
                                .child(
                                    text(line.clone())
                                        .font(theme::style(11.5, 470.0))
                                        .color(theme::ink())
                                        .wrap()
                                        .grow(1.0)
                                        .min_w(0.0),
                                ),
                        );
                    }
                    PatchNotesBlock::Paragraph(paragraph) => {
                        section = section.child(
                            text(paragraph.clone())
                                .font(theme::style(11.5, 450.0))
                                .color(theme::muted())
                                .wrap(),
                        );
                    }
                }
            }
            if index + 1 < entries.len() {
                section = section.child(el().w_full().h(1.0).fill(theme::border_faint()).mt(4.0));
            }
            list = list.child(section);
        }
    }

    let notes_box = col()
        .key("patch-notes-box")
        .w_full()
        .h(300.0)
        .padding(12.0)
        .radius(10.0)
        .clip_rounded(10.0)
        .fill(theme::inset_tint())
        .border(1.0, theme::border_faint())
        .child(
            col()
                .key("patch-notes-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .scroll_margin(SCROLL_END_PAD)
                .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
                    let resync_target = !matches!(pos.source, rune::ScrollSource::Programmatic);
                    s.update_patch_notes_scroll(pos.offset[1], pos.max[1], resync_target);
                    tx.live_only();
                })
                .child(col().w_full().pb(SCROLL_END_PAD).child(list)),
        );

    let dialog_body = col()
        .w_full()
        .gap(12.0)
        .px(20.0)
        .pt(20.0)
        .pb(16.0)
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(
                    el().size(30.0, 30.0)
                        .radius(9.0)
                        .fill(theme::alpha(theme::green(), 0.16))
                        .border(1.0, theme::alpha(theme::green(), 0.42))
                        .center()
                        .child(
                            text("NEW")
                                .font(theme::style(9.5, 720.0))
                                .color(theme::green_soft()),
                        ),
                )
                .child(
                    col()
                        .gap(1.0)
                        .child(
                            text("Patch notes")
                                .font(theme::style(17.0, 650.0))
                                .color(theme::ink()),
                        )
                        .child(
                            text(format!("Runecall v{}", crate::model::APP_VERSION))
                                .font(theme::style(10.5, 450.0))
                                .color(theme::faint()),
                        ),
                ),
        )
        .child(notes_box);

    let footer_bar = row()
        .key("patch-notes-footer")
        .w_full()
        .h(FOOTER_HEIGHT)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .fill(theme::footer_fill())
        .child(footer_hint_choices(&["Enter", "Esc"], "Close"))
        .child(footer_hint("↑↓", "Scroll"));

    let dialog = col()
        .key("patch-notes-dialog")
        .role("dialog")
        .label("Patch notes")
        .focusable(true)
        .autofocus()
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| s.handle_patch_notes_key(ev, tx))
        .w(500.0)
        .radius(16.0)
        .clip_rounded(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(dialog_body)
        .child(el().w_full().h(1.0).fill(theme::border_faint()))
        .child(footer_bar);

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn rename_dialog(s: &AppState, old_name: &str) -> El {
    let input = text_input(&s.rename_draft, theme::style(15.0, 500.0))
        .key("rename-input")
        .label(format!("Rename {old_name}"))
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder("New name", theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.rename_draft)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| s.rename_error = None)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_rename_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_rename_file(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let save = row()
        .key("rename-save")
        .role("button")
        .label("Rename")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_rename_file(tx))
        .child(
            text("Rename")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("rename-dialog")
        .role("dialog")
        .label(format!("Rename {old_name}"))
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(400.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(
            18.0,
            54.0,
            theme::shadow(),
        )
        .child(
            row().gap(8.0).center_y().child(alias_badge("file")).child(
                text(format!("Rename \"{old_name}\""))
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .children(s.rename_error.as_ref().map(|error| {
            text(error.clone())
                .font(theme::style(11.5, 520.0))
                .color(theme::rose())
                .wrap()
        }))
        .child(
            text(if cfg!(target_os = "linux") {
                "Include the extension if needed. Invalid filename characters and existing names are rejected."
            } else {
                "Include the extension if needed. Invalid Windows characters and existing names are rejected."
            })
                .font(theme::style(11.5, 450.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0))
                .child(cancel)
                .child(save),
        );

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn create_entry_dialog(s: &AppState, parent: &std::path::Path, kind: NewEntryKind) -> El {
    let title = format!("New {}", kind.noun());
    let input = text_input(&s.create_draft, theme::style(15.0, 500.0))
        .key("create-input")
        .label(title.clone())
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder(kind.default_name(), theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.create_draft)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| s.create_error = None)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_create_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_create_entry(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let save = row()
        .key("create-save")
        .role("button")
        .label(format!("Create {}", kind.noun()))
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_create_entry(tx))
        .child(
            text("Create")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("create-dialog")
        .role("dialog")
        .label(format!("{title} in {}", parent.display()))
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(440.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(alias_badge(kind.noun()))
                .child(
                    text(title)
                        .font(theme::style(15.0, 640.0))
                        .color(theme::ink())
                        .truncate(),
                ),
        )
        .child(
            text(parent.display().to_string())
                .font(theme::style(10.5, 450.0))
                .color(theme::faint())
                .truncate(),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .children(s.create_error.as_ref().map(|error| {
            text(error.clone())
                .font(theme::style(11.5, 520.0))
                .color(theme::rose())
                .wrap()
        }))
        .child(
            text(if cfg!(target_os = "linux") {
                "Invalid filename characters and existing names are rejected."
            } else {
                "Invalid Windows characters and existing names are rejected."
            })
            .font(theme::style(11.5, 450.0))
            .color(theme::muted())
            .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0))
                .child(cancel)
                .child(save),
        );

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn move_dialog(s: &AppState, count: usize, old_name: &str) -> El {
    let heading = if count == 1 {
        format!("Move \"{old_name}\"")
    } else {
        format!("Move {count} items")
    };
    let input = text_input(&s.move_draft, theme::style(14.0, 500.0))
        .key("move-input")
        .label(if count == 1 {
            format!("Move {old_name} to folder")
        } else {
            format!("Move {count} items to folder")
        })
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder(
            "Destination folder (e.g. C:\\Users\\you\\Documents)",
            theme::muted(),
        )
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.move_draft)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| s.move_error = None)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_move_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_move_path(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let save = row()
        .key("move-save")
        .role("button")
        .label("Move")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_move_path(tx))
        .child(
            text("Move")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("move-dialog")
        .role("dialog")
        .label(heading.clone())
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(440.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(
            18.0,
            54.0,
            theme::shadow(),
        )
        .child(
            row().gap(8.0).center_y().child(alias_badge("move")).child(
                text(heading)
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .children(s.move_error.as_ref().map(|error| {
            text(error.clone())
                .font(theme::style(11.5, 520.0))
                .color(theme::rose())
                .wrap()
        }))
        .child(
            text(if count == 1 {
                "Enter an absolute destination folder. The item keeps its name and existing items are never overwritten."
            } else {
                "Enter an absolute destination folder. Items keep their names and existing items are never overwritten."
            })
                .font(theme::style(11.5, 450.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0))
                .child(cancel)
                .child(save),
        );

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn save_image_dialog(s: &AppState) -> El {
    let input = text_input(&s.save_draft, theme::style(14.0, 500.0))
        .key("save-input")
        .label("Save image to file")
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder(
            "Destination file (e.g. C:\\Users\\you\\Pictures\\runecall.png)",
            theme::muted(),
        )
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.save_draft)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| s.save_error = None)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_save_image_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_save_image(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let save = row()
        .key("save-save")
        .role("button")
        .label("Save image")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_save_image(tx))
        .child(
            text("Save")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("save-dialog")
        .role("dialog")
        .label("Save image")
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(460.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(
            row().gap(8.0).center_y().child(alias_badge("img")).child(
                text("Save image")
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .children(s.save_error.as_ref().map(|error| {
            text(error.clone())
                .font(theme::style(11.5, 520.0))
                .color(theme::rose())
                .wrap()
        }))
        .child(
            text("Enter an absolute file path. Existing files are never overwritten.")
                .font(theme::style(11.5, 450.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0))
                .child(cancel)
                .child(save),
        );

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn backup_dialog(s: &AppState, mode: crate::model::BackupMode) -> El {
    use crate::model::BackupMode;
    let exporting = mode == BackupMode::Export;
    let heading = if exporting {
        "Export backup"
    } else {
        "Import backup"
    };
    let input = text_input(&s.backup_draft, theme::style(14.0, 500.0))
        .key("backup-input")
        .label(if exporting {
            "Export backup to file"
        } else {
            "Import backup from file"
        })
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder(
            if exporting {
                "Destination file (e.g. C:\\Users\\you\\Documents\\runecall-backup.json)"
            } else {
                "Backup file path (e.g. C:\\Users\\you\\Documents\\runecall-backup.json)"
            },
            theme::muted(),
        )
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.backup_draft)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| s.backup_error = None)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_backup_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_backup(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let submit_label = if exporting { "Export" } else { "Import" };
    let save = row()
        .key("backup-save")
        .role("button")
        .label(submit_label)
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_backup(tx))
        .child(
            text(submit_label)
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("backup-dialog")
        .role("dialog")
        .label(heading)
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(470.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(
            18.0,
            54.0,
            theme::shadow(),
        )
        .child(
            row().gap(8.0).center_y().child(alias_badge("cfg")).child(
                text(heading)
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .children(s.backup_error.as_ref().map(|error| {
            text(error.clone())
                .font(theme::style(11.5, 520.0))
                .color(theme::rose())
                .wrap()
        }))
        .child(
            text(if exporting {
                "Exports settings, commands, snippets, and aliases as JSON. Existing files are never overwritten."
            } else {
                "Imports settings, commands, snippets, and aliases from a Runecall backup JSON file. You will be asked to confirm before anything changes."
            })
            .font(theme::style(11.5, 450.0))
            .color(theme::muted())
            .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0))
                .child(cancel)
                .child(save),
        );

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn view_keyword_dialog(s: &AppState, scope: Scope) -> El {
    let item_label = scope.view_title().unwrap_or(scope.label());
    let default_keyword = scope.view_keyword();
    let input = text_input(&s.view_keyword_draft, theme::style(15.0, 500.0))
        .key("view-keyword-input")
        .label(format!("Section keyword for {item_label}"))
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder("Short keyword (e.g. sys)", theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.view_keyword_draft)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_view_keyword_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_set_view_keyword(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let reset = dialog_button("view-keyword-clear", "Reset", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.clear_view_keyword(tx));
    let save = row()
        .key("view-keyword-save")
        .role("button")
        .label("Save section keyword")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_set_view_keyword(tx))
        .child(
            text("Save")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let help = if let Some(error) = &s.view_keyword_error {
        text(error.clone())
            .font(theme::style(11.5, 500.0))
            .color(theme::error_text())
            .wrap()
    } else {
        text(format!(
            "Used at the start of a query, for example `{} brightness`. Leave empty to reset to \"{default_keyword}\".",
            crate::model::view_keyword_for(scope, &s.local.view_keywords)
        ))
        .font(theme::style(11.5, 450.0))
        .color(theme::muted())
        .wrap()
    };
    let dialog = col()
        .key("view-keyword-dialog")
        .role("dialog")
        .label(format!("Change section keyword for {item_label}"))
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(396.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(
            row().gap(8.0).center_y().child(alias_badge("key")).child(
                text(format!("Section keyword: {item_label}"))
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .child(help)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(reset)
                .child(el().grow(1.0))
                .child(cancel)
                .child(save),
        );

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

fn alias_dialog(s: &AppState, item_label: &str) -> El {
    let input = text_input(&s.alias_draft, theme::style(15.0, 500.0))
        .key("alias-input")
        .label(format!("Alias for {item_label}"))
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder("Short alias (e.g. v, term, cb)", theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.alias_draft)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_alias_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_set_alias(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let clear = dialog_button("alias-clear", "Clear", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.clear_alias(tx));
    let save = row()
        .key("alias-save")
        .role("button")
        .label("Save alias")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_set_alias(tx))
        .child(
            text("Save")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("alias-dialog")
        .role("dialog")
        .label(format!("Set alias for {item_label}"))
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(376.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(
            row().gap(8.0).center_y().child(alias_badge("alias")).child(
                text(format!("Alias for {item_label}"))
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .child(
            text("Leave empty to remove the alias. Typing it in All jumps this item to the top.")
                .font(theme::style(11.5, 450.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(clear)
                .child(el().grow(1.0))
                .child(cancel)
                .child(save),
        );

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}
