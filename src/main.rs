#![forbid(unsafe_code)]

//! Rune Command — a keyboard-first command overlay for Windows.
//!
//! Phase 0 spike: hidden frameless window, global hotkey, tray icon, focus-loss dismissal,
//! and native Acrylic material. The full command deck is layered on in later stages.

use rune::{
    Align, App, AppHandle, AppSpec, Color, Cx, DisplayTarget, El, Key, KeyEvent, OverlayPlacement,
    ScreenEdge, Spring, SystemMaterial, TextEdit, TextStyle, Tray, TrayEvent, TrayIcon, TrayItem,
    TraySpec, Tx, WindowOptions, col, el, row, text, text_input,
};

const WINDOW_SIZE: (f32, f32) = (720.0, 488.0);
const PANEL_INSET: f32 = 14.0;
const PANEL_TOP: f32 = 82.0;

struct State {
    app: AppHandle<State>,
    _tray: Option<Tray>,
    query: TextEdit,
    open: bool,
    focused_once: bool,
    warning: Option<String>,
}

impl State {
    fn new(app: AppHandle<State>, tray: Option<Tray>, warning: Option<String>) -> Self {
        let mut query = TextEdit::new("");
        query.focused = true;
        Self { app, _tray: tray, query, open: false, focused_once: false, warning }
    }

    fn open(&mut self, tx: &mut Tx) {
        self.query.clear();
        self.open = true;
        self.focused_once = false;
        self.app.place(
            DisplayTarget::UnderPointer,
            OverlayPlacement::Edge {
                edge: ScreenEdge::Top,
                margin: PANEL_TOP,
                align: Align::Center,
                inset: 0.0,
            },
        );
        if let Some(token) = tx.activation_token() {
            self.app.activate(token);
        } else {
            self.app.open();
        }
        tx.focus_when_shown("query", false);
    }

    fn hide(&mut self) {
        self.app.hide();
        self.open = false;
        self.focused_once = false;
        self.query.clear();
    }

    fn toggle(&mut self, tx: &mut Tx) {
        if self.open || self.app.is_visible() {
            self.hide();
        } else {
            self.open(tx);
        }
    }
}

fn toggle_launcher(s: &mut State, tx: &mut Tx) {
    s.toggle(tx);
}

fn on_focus(s: &mut State, focused: bool, _: &mut Tx) {
    if focused {
        s.focused_once = true;
    } else if s.open && s.focused_once {
        s.hide();
    }
}

fn on_key(s: &mut State, ev: &KeyEvent, _: &mut Tx) -> bool {
    if ev.key == Key::Escape && s.open {
        s.hide();
        true
    } else {
        false
    }
}

fn query_keys(s: &mut State, ev: &KeyEvent, _: &mut Tx) -> bool {
    if ev.key == Key::Escape {
        s.hide();
        true
    } else {
        false
    }
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    if !s.open {
        // The retained window is hidden while closed; keep its last presented frame transparent.
        return el().key("root").w_full().h_full();
    }
    let ink = Color { r: 0.965, g: 0.97, b: 1.0, a: 1.0 };
    let muted = Color { r: 0.64, g: 0.67, b: 0.77, a: 1.0 };
    let accent = Color { r: 0.46, g: 0.5, b: 1.0, a: 1.0 };
    let dark = cx.system_dark();

    let input = text_input(&s.query, TextStyle::new(20.0, 450.0))
        .key("query")
        .label("Search apps, windows, and clipboard")
        .single_line()
        .grow(1.0)
        .color(ink)
        .placeholder("Search apps, windows, clipboard, or type 2+2…", muted)
        .on_edit(|s: &mut State| &mut s.query)
        .on_input_key(query_keys)
        .on_submit(|s: &mut State, _: &mut Tx| s.hide());

    let mut body = col().w_full().grow(1.0).gap(10.0);
    if let Some(warning) = &s.warning {
        body = body.child(
            row()
                .key("warning")
                .w_full()
                .px(14.0)
                .py(10.0)
                .radius(10.0)
                .fill(Color { r: 0.35, g: 0.2, b: 0.08, a: 0.72 })
                .child(text(warning.clone()).font(TextStyle::new(13.0, 500.0)).color(Color::WHITE)),
        );
    }
    body = body.child(
        col()
            .key("placeholder")
            .w_full()
            .grow(1.0)
            .center()
            .gap(8.0)
            .child(text("Command deck is warming up").font(TextStyle::new(24.0, 650.0)).color(ink))
            .child(
                text(format!(
                    "Phase 0 spike · {} material · Alt+Space toggles",
                    if dark { "dark" } else { "light" }
                ))
                .font(TextStyle::new(14.0, 450.0))
                .color(muted),
            ),
    );

    let card = col()
        .key("card")
        .w_full()
        .h_full()
        .radius(20.0)
        .padding(16.0)
        .gap(8.0)
        .shadow(14.0, 40.0, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.46 })
        .system_material(SystemMaterial::Popover)
        .fill(Color { r: 0.055, g: 0.06, b: 0.085, a: 0.58 })
        .border(1.0, Color::WHITE.alpha(0.12))
        .motion(Spring::new(0.26, 0.08))
        .child(
            row()
                .key("search-row")
                .w_full()
                .h(60.0)
                .px(8.0)
                .gap(12.0)
                .center_y()
                .child(
                    el()
                        .size(30.0, 30.0)
                        .radius(9.0)
                        .fill(accent)
                        .center()
                        .child(text("R").font(TextStyle::new(16.0, 750.0)).color(Color::WHITE)),
                )
                .child(input),
        )
        .child(el().h(1.0).w_full().fill(Color::WHITE.alpha(0.08)))
        .child(body);

    row().key("root").w_full().h_full().padding(PANEL_INSET).child(card)
}

fn window_options() -> WindowOptions {
    WindowOptions::default()
        .visible(false)
        .borderless(true)
        .transparent(true)
        .always_on_top(true)
        .resizable(false)
        .min_size((0.0, 0.0))
}

fn segment_distance(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { ((px - ax) * dx + (py - ay) * dy) / len2 } else { 0.0 }.clamp(0.0, 1.0);
    let (cx, cy) = (ax + dx * t, ay + dy * t);
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

fn tray_icon() -> TrayIcon {
    const SIZE: u32 = 44;
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    let (bg, fg) = ([98u8, 108, 255], [255u8, 255, 255]);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let dist = ((px - 22.0).powi(2) + (py - 22.0).powi(2)).sqrt();
            let coverage = (19.0 - dist + 0.5).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }
            let chevron = segment_distance(px, py, 15.5, 26.5, 22.0, 17.0)
                .min(segment_distance(px, py, 22.0, 17.0, 28.5, 26.5));
            let mark = (1.8 - chevron + 0.5).clamp(0.0, 1.0);
            let mut c = [0u8; 3];
            for i in 0..3 {
                c[i] = (bg[i] as f32 + (fg[i] as f32 - bg[i] as f32) * mark).round() as u8;
            }
            let idx = ((y * SIZE + x) * 4) as usize;
            pixels[idx..idx + 4].copy_from_slice(&[c[0], c[1], c[2], (coverage * 255.0).round() as u8]);
        }
    }
    TrayIcon::rgba(SIZE, SIZE, pixels)
}

fn tray_menu() -> Vec<TrayItem> {
    vec![
        TrayItem::action("open", "Open Rune Command"),
        TrayItem::Separator,
        TrayItem::action("quit", "Quit"),
    ]
}

fn main() {
    if !rune::single_instance("dev.rune.rune-command") {
        return;
    }
    let headless = rune::is_headless();

    let spec = AppSpec::<State> {
        on_key: Some(on_key),
        ..AppSpec::new("Rune Command", WINDOW_SIZE, || unreachable!(), view)
    };
    let mut app = App::new(spec)
        .window_options(window_options())
        .keep_running()
        .global_shortcut("alt+space", toggle_launcher)
        .on_focus(on_focus);

    let shortcut_probe = app.handle();
    app = app.on_ready(move |_| {
        let errors = shortcut_probe.take_shortcut_errors();
        if !errors.is_empty() {
            let message = format!("Could not register Alt+Space: {:?}. Use the tray icon or edit config.toml.", errors[0]);
            shortcut_probe.update(move |s, _| s.warning = Some(message));
        }
    });

    let mut warning = None;
    let tray = if headless {
        None
    } else {
        let tray_app = app.handle();
        let tray_spec = TraySpec::new("dev.rune.rune-command", "Rune Command", tray_icon())
            .tooltip("Rune Command — Alt+Space")
            .menu(tray_menu());
        match Tray::new(tray_spec, move |event| match event {
            TrayEvent::Activate { .. } => {
                let _ = tray_app.update(|s, tx| s.toggle(tx));
            }
            TrayEvent::Menu(id) => match id.as_str() {
                "open" => {
                    let _ = tray_app.update(|s, tx| {
                        if !s.open && !s.app.is_visible() {
                            s.open(tx);
                        }
                    });
                }
                "quit" => tray_app.quit(),
                _ => {}
            },
            _ => {}
        }) {
            Ok(tray) => Some(tray),
            Err(err) => {
                warning = Some(format!("System tray unavailable: {err}"));
                None
            }
        }
    };

    let me = app.handle();
    app = app.init(move || State::new(me.clone(), tray, warning));
    app.run();
}
