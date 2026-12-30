use super::*;

pub(super) fn plugin_gradient(
    seed: u32,
    width: u32,
    height: u32,
    top: [u8; 3],
    bottom: [u8; 3],
) -> Pixels {
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    let fx = ((seed.wrapping_mul(37) % 70) as f32) / 100.0 + 0.15;
    let fy = ((seed.wrapping_mul(53) % 40) as f32) / 100.0 + 0.18;
    for y in 0..height {
        let ty = y as f32 / (height.max(2) - 1) as f32;
        for x in 0..width {
            let tx = x as f32 / (width.max(2) - 1) as f32;
            let wave = ((tx * 5.0 + ty * 2.3 + seed as f32 * 0.31).sin() * 0.5 + 0.5) * 0.16;
            let blend = (ty * 0.82 + wave).clamp(0.0, 1.0);
            let mix = |a: u8, b: u8| a as f32 + (b as f32 - a as f32) * blend;
            let mut r = mix(top[0], bottom[0]);
            let mut g = mix(top[1], bottom[1]);
            let mut b = mix(top[2], bottom[2]);
            let dx = tx - fx;
            let dy = ty - fy;
            let glow = (1.0 - (dx * dx + dy * dy).sqrt() * 2.2)
                .clamp(0.0, 1.0)
                .powf(2.0);
            r += glow * 52.0;
            g += glow * 48.0;
            b += glow * 42.0;
            let sheen = ((tx * 0.8 + ty * 1.4 + seed as f32 * 0.13).fract() * 9.0 - 4.5).sin();
            let sheen = if sheen > 0.82 {
                (sheen - 0.82) * 220.0
            } else {
                0.0
            };
            r += sheen;
            g += sheen;
            b += sheen;
            let edge_x = (tx * 2.0 - 1.0).abs();
            let edge_y = (ty * 2.0 - 1.0).abs();
            let vignette = 1.0 - 0.28 * (edge_x * edge_x * edge_y * edge_y).powf(0.35);
            let index = ((y * width + x) * 4) as usize;
            rgba[index] = (r * vignette).clamp(0.0, 255.0) as u8;
            rgba[index + 1] = (g * vignette).clamp(0.0, 255.0) as u8;
            rgba[index + 2] = (b * vignette).clamp(0.0, 255.0) as u8;
            rgba[index + 3] = 255;
        }
    }
    Pixels::from_rgba(width, height, rgba)
}

pub(super) fn register_plugin_art(
    state: &mut AppState,
    plugin_id: &str,
    url: &str,
    seed: u32,
    size: (u32, u32),
    palette: ([u8; 3], [u8; 3]),
) -> IconRef {
    let source = IconSource::Url(url.to_owned());
    let pixels = plugin_gradient(seed, size.0, size.1, palette.0, palette.1);
    let byte_len = (size.0 as usize)
        .saturating_mul(size.1 as usize)
        .saturating_mul(4);
    state.plugins.insert_artwork(
        artwork_cache_key(plugin_id, &source, size.0, size.1),
        pixels,
        byte_len,
    );
    IconRef {
        source,
        tint: None,
        rounded: true,
    }
}

pub(super) fn action(
    id: &str,
    title: &str,
    tone: Tone,
    kind: ActionKind,
    confirm: Option<ConfirmDialog>,
) -> Action {
    Action {
        id: id.to_owned(),
        title: title.to_owned(),
        icon: None,
        shortcut: None,
        footer_hint: false,
        tone,
        confirm,
        kind,
    }
}

pub(super) fn plugin_demo_state(
    state: &mut AppState,
    plugin_id: &str,
    plugin_name: &str,
    command_id: &str,
    frame: RenderFrame,
) -> PluginViewState {
    let mut plugin = PluginViewState::new(plugin_id, plugin_name, command_id);
    plugin.apply_frame(frame);
    plugin.loading = false;
    state.plugins.view = Some(plugin);
    state.overlays.subview = Some(SubView::Plugin);
    state.search.query = rune::TextEdit::new("");
    state.search.query.focused = true;
    state.sync_plugin_form_edits();
    state.refresh_overlays();
    state.plugins.view.clone().expect("plugin view")
}

pub(super) struct DemoTrack<'a> {
    id: &'a str,
    title: &'a str,
    artist: &'a str,
    album: &'a str,
    duration: &'a str,
    tag: Option<(&'a str, Tone)>,
    seed: u32,
    palette: ([u8; 3], [u8; 3]),
}

pub(super) fn spotify_track(state: &mut AppState, track: DemoTrack<'_>) -> ListItem {
    let DemoTrack {
        id,
        title,
        artist,
        album,
        duration,
        tag,
        seed,
        palette,
    } = track;
    let icon_url = format!("https://cdn.runecall.invalid/spotify/{id}.png");
    let hero_url = format!("https://cdn.runecall.invalid/spotify/{id}-hero.png");
    let icon = register_plugin_art(state, "spotify", &icon_url, seed, (96, 96), palette);
    let image = register_plugin_art(state, "spotify", &hero_url, seed + 11, (480, 320), palette);
    let mut accessories = vec![Accessory {
        text: Some(duration.to_owned()),
        tone: Tone::Muted,
        ..Accessory::default()
    }];
    if let Some((label, tone)) = tag {
        accessories.push(Accessory {
            tag: Some(label.to_owned()),
            tone,
            ..Accessory::default()
        });
    }
    ListItem {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: Some(format!("{artist} · {album}")),
        icon: Some(icon),
        accessories,
        detail: Some(DetailContent {
            markdown: Some(format!(
                "# {title}\n\n**{artist}** · *{album}*\n\nA late-night synth anthem built on a driving bass line, neon pads, and a chorus that opens up like a city skyline.\n\n- Duration: {duration}\n- Album: {album}\n- Source: Spotify plugin"
            )),
            image: Some(image),
            metadata: vec![
                MetadataItem::Label {
                    title: "Artist".into(),
                    value: artist.to_owned(),
                    tone: Tone::Accent,
                },
                MetadataItem::Label {
                    title: "Album".into(),
                    value: album.to_owned(),
                    tone: Tone::Neutral,
                },
                MetadataItem::TagList {
                    title: "Mood".into(),
                    tags: vec![Accessory {
                        tag: Some("Electronic".into()),
                        tone: Tone::Accent,
                        ..Accessory::default()
                    }],
                },
            ],
            markdown_first: false,
            separate_boxes: true,
        }),
        actions: Some(ActionPanel {
            sections: vec![ActionSection {
                title: Some("Playback".into()),
                actions: vec![
                    action(
                        "play",
                        "Play track",
                        Tone::Success,
                        ActionKind::Callback {
                            payload: serde_json::json!({"track": id}),
                        },
                        None,
                    ),
                    action(
                        "queue",
                        "Add to queue",
                        Tone::Accent,
                        ActionKind::Callback {
                            payload: serde_json::json!({"queue": id}),
                        },
                        None,
                    ),
                    action(
                        "copy",
                        "Copy track link",
                        Tone::Neutral,
                        ActionKind::CopyText {
                            text: format!("https://open.spotify.com/track/{id}"),
                            conceal: false,
                        },
                        None,
                    ),
                ],
            }],
        }),
        keywords: vec![artist.to_owned(), album.to_owned(), "music".into()],
    }
}

// ---- Plugin view scenes ----------------------------------------------------------------------
pub fn scene_plugin_context_menu(state: &mut AppState) {
    scene_plugin_list(state);
    if let Some(view) = state.plugins.view.as_mut() {
        view.context_menu = Some(crate::app::ContextMenuState {
            x: 320.0,
            y: 230.0,
            selected: 1,
        });
    }
    state.search.query.focused = false;
}

pub fn scene_plugin_list(state: &mut AppState) {
    apply_demo(state);
    let items = vec![
        spotify_track(
            state,
            DemoTrack {
                id: "midnight-city",
                title: "Midnight City",
                artist: "M83",
                album: "Hurry Up, We're Dreaming",
                duration: "4:03",
                tag: Some(("Hi-Res", Tone::Accent)),
                seed: 11,
                palette: ([24, 36, 92], [129, 57, 196]),
            },
        ),
        spotify_track(
            state,
            DemoTrack {
                id: "blinding-lights",
                title: "Blinding Lights",
                artist: "The Weeknd",
                album: "After Hours",
                duration: "3:20",
                tag: Some(("Hot", Tone::Warning)),
                seed: 19,
                palette: ([148, 22, 54], [242, 112, 54]),
            },
        ),
        spotify_track(
            state,
            DemoTrack {
                id: "starboy",
                title: "Starboy",
                artist: "The Weeknd",
                album: "Starboy",
                duration: "3:50",
                tag: None,
                seed: 23,
                palette: ([46, 16, 78], [190, 45, 88]),
            },
        ),
        spotify_track(
            state,
            DemoTrack {
                id: "levitating",
                title: "Levitating",
                artist: "Dua Lipa",
                album: "Future Nostalgia",
                duration: "3:23",
                tag: Some(("Explicit", Tone::Muted)),
                seed: 31,
                palette: ([18, 94, 126], [247, 184, 88]),
            },
        ),
    ];
    let playlist = ListItem {
        id: "discover-weekly".into(),
        title: "Discover Weekly".into(),
        subtitle: Some("Your weekly mixtape of fresh music".into()),
        icon: Some(IconRef {
            source: IconSource::Named("music".into()),
            tint: Some(Tone::Accent),
            rounded: true,
        }),
        accessories: vec![Accessory {
            tag: Some("Playlist".into()),
            tone: Tone::Success,
            ..Accessory::default()
        }],
        detail: Some(DetailContent {
            markdown: Some(
                "## Discover Weekly\n\nThirty songs picked from what you have been listening to, refreshed every Monday.\n\nBrowse the full playlist or press **Enter** to start playback.".into(),
            ),
            image: None,
            metadata: vec![MetadataItem::Label {
                title: "Updated".into(),
                value: "Every Monday".into(),
                tone: Tone::Success,
            }],
            markdown_first: false,
            separate_boxes: true,
        }),
        actions: None,
        keywords: vec!["playlist".into(), "mix".into()],
    };
    let view = ListView {
        id: "music".into(),
        title: "Music Library".into(),
        search_placeholder: Some("Search tracks, artists, or albums...".into()),
        client_filtering: true,
        filter_dropdown: Some(FilterDropdown {
            id: "kind".into(),
            placeholder: Some("Filter library".into()),
            value: Some("all".into()),
            options: vec![
                FilterOption {
                    id: "all".into(),
                    label: "All".into(),
                },
                FilterOption {
                    id: "tracks".into(),
                    label: "Tracks".into(),
                },
                FilterOption {
                    id: "albums".into(),
                    label: "Albums".into(),
                },
                FilterOption {
                    id: "playlists".into(),
                    label: "Playlists".into(),
                },
            ],
        }),
        showing_detail: true,
        sections: vec![
            ListSection {
                title: Some("Recently played".into()),
                subtitle: Some("Picked up where you left off".into()),
                items,
            },
            ListSection {
                title: Some("Made for you".into()),
                subtitle: None,
                items: vec![playlist],
            },
        ],
        root_actions: Some(ActionPanel {
            sections: vec![ActionSection {
                title: Some("Library".into()),
                actions: vec![
                    action(
                        "shuffle",
                        "Shuffle library",
                        Tone::Accent,
                        ActionKind::Callback {
                            payload: serde_json::json!({"shuffle": true}),
                        },
                        None,
                    ),
                    action(
                        "refresh",
                        "Refresh library",
                        Tone::Neutral,
                        ActionKind::Callback {
                            payload: serde_json::json!({"refresh": true}),
                        },
                        None,
                    ),
                ],
            }],
        }),
        ..ListView::default()
    };
    let _ = plugin_demo_state(
        state,
        "spotify",
        "Spotify",
        "search",
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(view)),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
}

pub(super) struct DemoGame {
    title: &'static str,
    subtitle: &'static str,
    slug: &'static str,
    badge: Option<(&'static str, Tone)>,
    seed: u32,
    palette: ([u8; 3], [u8; 3]),
}

pub fn scene_plugin_grid(state: &mut AppState) {
    apply_demo(state);
    let games = [
        DemoGame {
            title: "Hades II",
            subtitle: "Supergiant Games · 18.2 hrs",
            slug: "hades-2",
            badge: Some(("Installed", Tone::Success)),
            seed: 41,
            palette: ([32, 8, 44], [232, 67, 46]),
        },
        DemoGame {
            title: "Baldur's Gate 3",
            subtitle: "Larian Studios · 86.4 hrs",
            slug: "bg3",
            badge: Some(("Update", Tone::Accent)),
            seed: 47,
            palette: ([58, 30, 18], [214, 158, 74]),
        },
        DemoGame {
            title: "Elden Ring",
            subtitle: "FromSoftware · 112 hrs",
            slug: "elden-ring",
            badge: Some(("Installed", Tone::Success)),
            seed: 53,
            palette: ([18, 22, 32], [180, 141, 76]),
        },
        DemoGame {
            title: "Hollow Knight: Silksong",
            subtitle: "Team Cherry · 6.1 hrs",
            slug: "silksong",
            badge: Some(("New", Tone::Warning)),
            seed: 59,
            palette: ([104, 18, 24], [244, 236, 214]),
        },
        DemoGame {
            title: "Cyberpunk 2077",
            subtitle: "CD PROJEKT RED · 54.7 hrs",
            slug: "cyberpunk-2077",
            badge: Some(("Installed", Tone::Success)),
            seed: 61,
            palette: ([16, 32, 44], [236, 206, 38]),
        },
        DemoGame {
            title: "Stardew Valley",
            subtitle: "ConcernedApe · 203 hrs",
            slug: "stardew-valley",
            badge: None,
            seed: 67,
            palette: ([24, 76, 42], [252, 196, 84]),
        },
        DemoGame {
            title: "Counter-Strike 2",
            subtitle: "Valve · 31.9 hrs",
            slug: "cs2",
            badge: Some(("Sale", Tone::Danger)),
            seed: 71,
            palette: ([14, 26, 50], [236, 124, 42]),
        },
        DemoGame {
            title: "Disco Elysium",
            subtitle: "ZA/UM · 42.3 hrs",
            slug: "disco-elysium",
            badge: Some(("Installed", Tone::Success)),
            seed: 79,
            palette: ([12, 52, 58], [230, 154, 72]),
        },
    ];
    let mut items = Vec::new();
    for game in games {
        let DemoGame {
            title,
            subtitle,
            slug,
            badge,
            seed,
            palette,
        } = game;
        let url = format!("https://cdn.runecall.invalid/steam/{slug}.jpg");
        let image = register_plugin_art(state, "steam", &url, seed, (240, 360), palette);
        items.push(GridItem {
            id: slug.to_owned(),
            title: title.to_owned(),
            subtitle: Some(subtitle.to_owned()),
            image,
            badge: badge.map(|(label, tone)| Accessory {
                text: Some(label.to_owned()),
                tone,
                ..Accessory::default()
            }),
            detail: None,
            actions: Some(ActionPanel {
                sections: vec![ActionSection {
                    title: Some("Game".into()),
                    actions: vec![
                        action(
                            "play",
                            "Play",
                            Tone::Success,
                            ActionKind::OpenUri {
                                uri: format!("steam://run/{slug}"),
                            },
                            None,
                        ),
                        action(
                            "properties",
                            "Properties",
                            Tone::Neutral,
                            ActionKind::Callback {
                                payload: serde_json::json!({"game": slug}),
                            },
                            None,
                        ),
                        action(
                            "uninstall",
                            "Uninstall",
                            Tone::Danger,
                            ActionKind::Callback {
                                payload: serde_json::json!({"uninstall": slug}),
                            },
                            Some(ConfirmDialog {
                                title: format!("Uninstall {title}?"),
                                message: Some(
                                    "This removes the game files from this computer.".into(),
                                ),
                                confirm_label: "Uninstall".into(),
                                cancel_label: "Cancel".into(),
                                destructive: true,
                            }),
                        ),
                    ],
                }],
            }),
            keywords: vec!["game".into(), "steam".into(), title.to_ascii_lowercase()],
        });
    }
    let view = GridView {
        id: "library".into(),
        title: "Game Library".into(),
        search_placeholder: Some("Search your Steam library...".into()),
        client_filtering: true,
        columns: 4,
        aspect: GridAspect::Portrait2x3,
        filter_dropdown: Some(FilterDropdown {
            id: "filter".into(),
            placeholder: Some("Filter games".into()),
            value: Some("all".into()),
            options: vec![
                FilterOption {
                    id: "all".into(),
                    label: "All games".into(),
                },
                FilterOption {
                    id: "installed".into(),
                    label: "Installed".into(),
                },
                FilterOption {
                    id: "recent".into(),
                    label: "Recent".into(),
                },
                FilterOption {
                    id: "soundtracks".into(),
                    label: "Soundtracks".into(),
                },
            ],
        }),
        sections: vec![GridSection {
            title: Some("All games".into()),
            subtitle: Some("8 titles in your library".into()),
            items,
        }],
        root_actions: Some(ActionPanel {
            sections: vec![ActionSection {
                title: Some("Library".into()),
                actions: vec![
                    action(
                        "sort",
                        "Sort by recent",
                        Tone::Accent,
                        ActionKind::Callback {
                            payload: serde_json::json!({"sort": "recent"}),
                        },
                        None,
                    ),
                    action(
                        "verify",
                        "Verify downloads",
                        Tone::Neutral,
                        ActionKind::Callback {
                            payload: serde_json::json!({"verify": true}),
                        },
                        None,
                    ),
                ],
            }],
        }),
        ..GridView::default()
    };
    let _ = plugin_demo_state(
        state,
        "steam",
        "Steam",
        "library",
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Grid(view)),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    if let Some(entry) = state
        .plugins
        .view
        .as_mut()
        .and_then(|plugin| plugin.top_mut())
    {
        entry.selected_index = 1;
    }
}

pub fn scene_plugin_detail(state: &mut AppState) {
    apply_demo(state);
    let hero_url = "https://cdn.runecall.invalid/steam/hades-ii-banner.jpg";
    let hero = register_plugin_art(
        state,
        "steam",
        hero_url,
        41,
        (480, 360),
        ([28, 12, 48], [236, 78, 52]),
    );
    let view = DetailView {
        id: "hades-ii".into(),
        title: "Hades II".into(),
        is_loading: false,
        content: DetailContent {
            markdown: Some(
                "# Hades II\n\nBattle beyond the Underworld using dark sorcery to take on the Titan of Time in this bewitching sequel to the award-winning rogue-like dungeon crawler.\n\n## Highlights\n\n- **New locations** across the moonlit surface and the depths below.\n- **Staff and torches** with distinct attack patterns and boons.\n- **Cross-save** between desktop and handheld play.\n\n> \"Fast, fierce, and endlessly replayable - every run reveals another secret.\"\n\n### About this session\n\nUse `Enter` to launch, or open the action drawer with `Ctrl+K` to copy the store link. Visit the [official site](https://www.supergiantgames.com/) for the latest patch notes.\n\n```text\nRun 14  -  Night 03  -  Best clear: 27:42\n```".to_owned(),
            ),
            image: Some(hero),
            metadata: vec![
                MetadataItem::Label {
                    title: "Developer".into(),
                    value: "Supergiant Games".into(),
                    tone: Tone::Accent,
                },
                MetadataItem::Label {
                    title: "Release".into(),
                    value: "Early Access · 2024".into(),
                    tone: Tone::Neutral,
                },
                MetadataItem::Label {
                    title: "User score".into(),
                    value: "98% Overwhelmingly Positive".into(),
                    tone: Tone::Success,
                },
                MetadataItem::TagList {
                    title: "Tags".into(),
                    tags: vec![
                        Accessory {
                            tag: Some("Action Roguelike".into()),
                            tone: Tone::Accent,
                            ..Accessory::default()
                        },
                        Accessory {
                            tag: Some("Mythology".into()),
                            tone: Tone::Success,
                            ..Accessory::default()
                        },
                        Accessory {
                            tag: Some("Great Soundtrack".into()),
                            tone: Tone::Warning,
                            ..Accessory::default()
                        },
                        Accessory {
                            tag: Some("Singleplayer".into()),
                            tone: Tone::Muted,
                            ..Accessory::default()
                        },
                    ],
                },
                MetadataItem::Link {
                    title: "Store page".into(),
                    text: "Open Steam store page".into(),
                    url: "https://store.steampowered.com/app/1145350/Hades_II/".into(),
                },
                MetadataItem::Separator,
                MetadataItem::Label {
                    title: "Play time".into(),
                    value: "42.6 hours".into(),
                    tone: Tone::Warning,
                },
            ],
            markdown_first: false,
            separate_boxes: true,
        },
        actions: Some(ActionPanel {
            sections: vec![ActionSection {
                title: Some("Game".into()),
                actions: vec![
                    action(
                        "play",
                        "Play Hades II",
                        Tone::Success,
                        ActionKind::OpenUri {
                            uri: "steam://run/1145350".into(),
                        },
                        None,
                    ),
                    action(
                        "link",
                        "Copy store link",
                        Tone::Neutral,
                        ActionKind::CopyText {
                            text: "https://store.steampowered.com/app/1145350/".into(),
                            conceal: false,
                        },
                        None,
                    ),
                ],
            }],
        }),
    };
    let _ = plugin_demo_state(
        state,
        "steam",
        "Steam",
        "game-detail",
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Detail(view)),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
}

pub fn scene_plugin_form(state: &mut AppState) {
    apply_demo(state);
    let view = FormView {
        id: "connect".into(),
        title: "Connect account".into(),
        is_loading: false,
        submit_label: "Save account".into(),
        fields: vec![
            FormField {
                id: "display_name".into(),
                label: "Display name".into(),
                description: Some("Shown on your profile and shared playlists.".into()),
                required: true,
                error: None,
                kind: FormFieldKind::Text {
                    value: "Alex Rivera".into(),
                    placeholder: Some("Your name".into()),
                },
            },
            FormField {
                id: "api_key".into(),
                label: "API key".into(),
                description: Some(
                    "Stored in the encrypted plugin secret store and never shown in logs.".into(),
                ),
                required: true,
                error: None,
                kind: FormFieldKind::Password {
                    value: "sk_live_51N8xQ2v9".into(),
                    placeholder: Some("Paste your API key".into()),
                },
            },
            FormField {
                id: "server_url".into(),
                label: "Sync server".into(),
                description: Some("HTTPS endpoint used to sync saved tracks.".into()),
                required: true,
                error: None,
                kind: FormFieldKind::Text {
                    value: "   ".into(),
                    placeholder: Some("https://sync.example.com".into()),
                },
            },
            FormField {
                id: "region".into(),
                label: "Region".into(),
                description: Some("Closest data center for playback metadata.".into()),
                required: true,
                error: None,
                kind: FormFieldKind::Dropdown {
                    value: Some("eu".into()),
                    options: vec![
                        FilterOption {
                            id: "eu".into(),
                            label: "Europe (Frankfurt)".into(),
                        },
                        FilterOption {
                            id: "us".into(),
                            label: "United States (Virginia)".into(),
                        },
                        FilterOption {
                            id: "ap".into(),
                            label: "Asia Pacific (Tokyo)".into(),
                        },
                    ],
                },
            },
            FormField {
                id: "sync_enabled".into(),
                label: "Background sync".into(),
                description: Some("Refresh library changes while Runecall is open.".into()),
                required: true,
                error: None,
                kind: FormFieldKind::Checkbox {
                    value: true,
                    checkbox_label: Some("Keep my library in sync".into()),
                },
            },
        ],
        actions: Some(ActionPanel {
            sections: vec![ActionSection {
                title: Some("Account".into()),
                actions: vec![action(
                    "test",
                    "Test connection",
                    Tone::Accent,
                    ActionKind::Callback {
                        payload: serde_json::json!({"test": true}),
                    },
                    None,
                )],
            }],
        }),
    };
    let _ = plugin_demo_state(
        state,
        "spotify",
        "Spotify",
        "connect",
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Form(view)),
            toast: Some(Toast {
                title: "Account not connected".into(),
                message: Some("Fix the highlighted field and save again.".into()),
                style: ToastStyle::Error,
            }),
            search_text: None,
            status_bar: None,
        },
    );
    if let Some(plugin) = state.plugins.view.as_mut() {
        let _ = plugin.validate_form();
    }
}
