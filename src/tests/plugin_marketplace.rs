use super::*;

#[test]
fn settings_marketplace_loads_filters_and_installs_verified_zip() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let (zip, hash) = marketplace_zip_for("market-one", "1.0.0");
    let registry = marketplace_registry_two_plugins("1.0.0", &hash);
    let (mut rt, host) = runtime();
    host.set_plugin_registry_json(&registry);
    host.set_plugin_archive_bytes(&zip);
    rt.update(|s, _tx| {
        s.paths.plugins_dir = Some(plugins_dir.clone());
    });
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        host.marketplace_registry_requests().is_empty(),
        "visiting Installed sub-tab must not trigger a marketplace fetch"
    );
    tap_key(&mut rt, "settings-plugin-subtab-marketplace");
    assert!(rt.state.plugins.marketplace.loading);
    let url = host
        .marketplace_registry_requests()
        .pop()
        .expect("marketplace fetch request");
    assert_eq!(url, crate::model::DEFAULT_PLUGIN_REGISTRY_URL);
    let raw = host.fetch_plugin_registry(&url).unwrap();
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(raw), tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.plugins.marketplace.loading);
    assert_eq!(rt.state.plugins.marketplace.plugins.len(), 2);
    assert!(rt.find("marketplace-card-market-one").is_some());
    assert!(rt.find("marketplace-card-market-two").is_some());
    assert!(rt.find("plugin-verified-market-one").is_some());
    assert!(rt.find("marketplace-action-market-one").is_some());
    assert!(host.plugin_registry_fetches().contains(&url.to_owned()));

    rt.update(|s, _tx| s.plugins.marketplace.search.text = "different".into());
    rt.frame(1.0 / 60.0);
    assert!(rt.find("marketplace-card-market-one").is_none());
    assert!(rt.find("marketplace-card-market-two").is_some());
    rt.update(|s, _tx| s.plugins.marketplace.search.text = "mkt".into());
    rt.frame(1.0 / 60.0);
    assert!(rt.find("marketplace-card-market-one").is_some());
    assert!(rt.find("marketplace-card-market-two").is_none());
    rt.update(|s, _tx| s.plugins.marketplace.search.text.clear());
    rt.frame(1.0 / 60.0);
    rt.update(|_, tx| tx.focus("marketplace-action-market-one", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.plugins.marketplace.confirm_install.as_deref(),
        Some("market-one")
    );
    assert!(rt.find("marketplace-confirm-market-one").is_some());
    assert!(rt.find("marketplace-cancel-market-one").is_some());
    rt.update(|_, tx| tx.focus("marketplace-confirm-market-one", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        rt.state.plugins.marketplace.busy_plugin.as_deref(),
        Some("market-one")
    );
    let request = host
        .marketplace_install_requests()
        .pop()
        .expect("marketplace install request");
    assert_eq!(request.plugin_id, "market-one");
    assert_eq!(request.expected_version.as_deref(), Some("1.0.0"));
    assert_eq!(request.url, "https://example.com/market-one.zip");
    assert_eq!(request.sha256, hash);
    assert_eq!(request.plugins_dir, plugins_dir);

    let bytes = host.download_plugin_archive(&request.url).unwrap();
    let installed_result = crate::plugins::marketplace::extract_verified_plugin_zip(
        &bytes,
        &request.plugin_id,
        &request.sha256,
        &request.plugins_dir,
    );
    assert!(installed_result.is_ok(), "{installed_result:?}");
    host.set_discovered_plugins(
        vec![installed_marketplace_plugin(
            "market-one",
            "1.0.0",
            &plugins_dir,
        )],
        Vec::new(),
    );
    rt.update(|s, tx| {
        s.finish_marketplace_install("market-one".into(), installed_result, tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.plugins.installed.iter().any(|plugin| {
        plugin.manifest.id == "market-one" && plugin.manifest.version == "1.0.0"
    }));
    assert!(rt.state.plugins.marketplace.busy_plugin.is_none());
    assert!(
        rt.state
            .plugins
            .marketplace
            .status
            .as_ref()
            .is_some_and(|notice| notice.text.contains("Installed market-one"))
    );
    assert!(rt.find("marketplace-action-market-one").is_none());
    assert!(rt.find("marketplace-installed-market-one").is_some());
    assert!(rt.find("marketplace-card-market-one").is_some());
}

#[test]
fn settings_marketplace_update_replaces_existing_plugin_folder() {
    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let existing = plugins_dir.join("market-one");
    std::fs::create_dir_all(&existing).unwrap();
    std::fs::write(existing.join("old.txt"), b"old").unwrap();
    let installed = installed_marketplace_plugin("market-one", "1.0.0", &plugins_dir);
    let (mut rt, host) = runtime_with_discovered(vec![installed]);
    let (zip, hash) = marketplace_zip_for("market-one", "2.0.0");
    let registry = marketplace_registry_two_plugins("2.0.0", &hash);
    host.set_plugin_registry_json(&registry);
    host.set_plugin_archive_bytes(&zip);
    rt.update(|s, _tx| s.paths.plugins_dir = Some(plugins_dir.clone()));
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        host.marketplace_registry_requests().is_empty(),
        "visiting Installed sub-tab must not trigger a marketplace fetch"
    );
    tap_key(&mut rt, "settings-plugin-subtab-marketplace");
    let raw = host
        .fetch_plugin_registry(crate::model::DEFAULT_PLUGIN_REGISTRY_URL)
        .unwrap();
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(raw), tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("marketplace-action-market-one").is_some());
    rt.update(|_, tx| tx.focus("marketplace-action-market-one", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    rt.update(|_, tx| tx.focus("marketplace-confirm-market-one", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    let request = host
        .marketplace_install_requests()
        .pop()
        .expect("update install request");
    assert_eq!(request.sha256, hash);
    let bytes = host.download_plugin_archive(&request.url).unwrap();
    let result = crate::plugins::marketplace::extract_verified_plugin_zip(
        &bytes,
        &request.plugin_id,
        &request.sha256,
        &request.plugins_dir,
    );
    assert!(result.is_ok(), "{result:?}");
    let manifest =
        std::fs::read_to_string(plugins_dir.join("market-one").join("plugin.toml")).unwrap();
    assert!(manifest.contains("version = \"2.0.0\""));
    assert!(!plugins_dir.join("market-one").join("old.txt").exists());
    host.set_discovered_plugins(
        vec![installed_marketplace_plugin(
            "market-one",
            "2.0.0",
            &plugins_dir,
        )],
        Vec::new(),
    );
    rt.update(|s, tx| s.finish_marketplace_install("market-one".into(), result, tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.plugins.installed.iter().any(|plugin| {
        plugin.manifest.id == "market-one" && plugin.manifest.version == "2.0.0"
    }));
    assert!(rt.find("marketplace-action-market-one").is_none());
    assert!(rt.find("marketplace-installed-market-one").is_some());
}

#[test]
fn settings_marketplace_offline_fetch_uses_cached_catalog() {
    let (zip, hash) = marketplace_zip_for("market-one", "1.0.0");
    let _ = zip;
    let registry = marketplace_registry_two_plugins("1.0.0", &hash);
    let (mut rt, host) = runtime();
    host.set_plugin_registry_cache(Some(&registry));
    host.set_plugin_registry_error(Some("network down"));
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        host.marketplace_registry_requests().is_empty(),
        "visiting Installed sub-tab must not trigger a marketplace fetch"
    );
    tap_key(&mut rt, "settings-plugin-subtab-marketplace");
    let url = host
        .marketplace_registry_requests()
        .pop()
        .expect("marketplace fetch request");
    let err = host.fetch_plugin_registry(&url).unwrap_err();
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Err(err), tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.plugins.marketplace.plugins.len(), 2);
    assert!(
        rt.state
            .plugins
            .marketplace
            .error
            .as_deref()
            .is_some_and(|error| error.contains("Offline"))
    );
    assert!(rt.find("marketplace-error").is_some());
    assert!(rt.find("marketplace-card-market-one").is_some());
}

#[test]
fn marketplace_icons_load_only_for_mounted_cards_and_deduplicate() {
    use crate::plugins::artwork::{
        ArtworkLifecycle, MARKETPLACE_ARTWORK_GENERATION, MARKETPLACE_ICON_SIZE,
        marketplace_icon_cache_key,
    };
    use runecall_plugin_proto::ui::IconSource;

    let dir = tempfile::tempdir().unwrap();
    let first_url = "https://raw.githubusercontent.com/nerhZ/Runecall-Steam/main/assets/steam.svg";
    let second_url = "https://cdn.example.com/spotify.png";
    let registry = marketplace_registry_with_icons(&[
        ("market-one", Some(first_url)),
        ("market-two", Some(second_url)),
    ]);
    let (mut rt, host) = runtime();
    rt.update(|s, _tx| {
        s.paths.plugin_cache_dir = Some(dir.path().join("plugin-cache"));
    });
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    rt.update(|s, _tx| s.plugins.marketplace.search.text = "one".into());
    tap_key(&mut rt, "settings-plugin-subtab-marketplace");
    rt.frame(1.0 / 60.0);

    assert!(rt.find("marketplace-card-market-one").is_some());
    assert!(rt.find("marketplace-card-market-two").is_none());
    let requests = host.plugin_artwork_requests();
    assert_eq!(
        requests.len(),
        1,
        "only the mounted, filtered card may request artwork"
    );
    let first = &requests[0];
    assert_eq!(first.lifecycle, ArtworkLifecycle::Marketplace);
    assert_eq!(first.generation, MARKETPLACE_ARTWORK_GENERATION);
    assert_eq!(first.plugin_id, "market-one");
    assert_eq!(
        first.key,
        marketplace_icon_cache_key("market-one", first_url)
    );
    assert_eq!(first.source, IconSource::Url(first_url.to_owned()));
    assert_eq!(first.max_width, MARKETPLACE_ICON_SIZE);
    assert_eq!(first.max_height, MARKETPLACE_ICON_SIZE);
    assert_eq!(
        first.permissions.network,
        vec!["raw.githubusercontent.com".to_owned()]
    );
    assert!(first.permissions.fs_read.is_empty());
    assert!(first.fs_vars.is_empty());
    assert!(first.preferences.is_empty());
    assert_eq!(
        first.cache_dir,
        dir.path().join("plugin-cache").join("marketplace-icons")
    );

    rt.update(|s, _tx| s.queue_marketplace_icon("market-one"));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        host.plugin_artwork_requests().len(),
        1,
        "pending cards must not enqueue duplicates"
    );

    rt.update(|s, _tx| s.plugins.marketplace.search.text.clear());
    rt.frame(1.0 / 60.0);
    assert!(rt.find("marketplace-card-market-two").is_some());
    let requests = host.plugin_artwork_requests();
    assert_eq!(
        requests.len(),
        2,
        "the newly mounted second card loads once"
    );
    let second = requests
        .iter()
        .find(|request| request.plugin_id == "market-two")
        .expect("second icon request");
    assert_eq!(second.source, IconSource::Url(second_url.to_owned()));
    assert_eq!(
        second.permissions.network,
        vec!["cdn.example.com".to_owned()]
    );

    tap_key(&mut rt, "settings-plugin-subtab-installed");
    tap_key(&mut rt, "settings-plugin-subtab-marketplace");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        host.plugin_artwork_requests().len(),
        2,
        "remounting cards deduplicates requests that are still pending"
    );
}

#[test]
fn marketplace_icons_mount_in_shared_settings_window() {
    let host = FakeHost::with_windows(fixtures::demo_windows());
    let (state, host) = state_with(host, fixtures::demo_windows());
    let mut rt = Runtime::new(
        state,
        view::settings_window_view,
        crate::settings_window::SIZE,
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.update(|s, _tx| {
        s.settings_ui.window_open = true;
        s.settings_ui.tab = crate::model::SettingsTab::Plugins;
        s.plugins.settings.subtab = crate::model::PluginSettingsSubTab::Marketplace;
        s.plugins.marketplace.plugins = vec![crate::plugins::marketplace::MarketplacePlugin {
            id: "market-one".into(),
            name: "Market One".into(),
            icon_url: Some("https://cdn.example.com/market-one.svg".into()),
            ..crate::plugins::marketplace::MarketplacePlugin::default()
        }];
    });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    assert!(rt.find("marketplace-card-market-one").is_some());
    let requests = host.plugin_artwork_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].plugin_id, "market-one");
    assert_eq!(
        requests[0].permissions.network,
        vec!["cdn.example.com".to_owned()]
    );
}

#[test]
fn marketplace_icons_are_limited_to_the_mounted_scroll_window() {
    let host = FakeHost::with_windows(fixtures::demo_windows());
    let (state, host) = state_with(host, fixtures::demo_windows());
    let mut rt = Runtime::new(
        state,
        view::settings_window_view,
        crate::settings_window::SIZE,
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.update(|s, _tx| {
        s.settings_ui.window_open = true;
        s.settings_ui.tab = crate::model::SettingsTab::Plugins;
        s.plugins.settings.subtab = crate::model::PluginSettingsSubTab::Marketplace;
        s.plugins.marketplace.plugins = (0..24)
            .map(|index| {
                let id = format!("market-{index:02}");
                crate::plugins::marketplace::MarketplacePlugin {
                    name: format!("Market {index:02}"),
                    icon_url: Some(format!("https://cdn.example.com/{id}.svg")),
                    id,
                    ..crate::plugins::marketplace::MarketplacePlugin::default()
                }
            })
            .collect();
    });
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }

    let initial = host.plugin_artwork_requests();
    assert!(!initial.is_empty(), "visible cards should request icons");
    assert!(
        initial.len() < 24,
        "offscreen cards must not all mount and fetch: {} requests",
        initial.len()
    );
    assert!(
        !initial
            .iter()
            .any(|request| request.plugin_id == "market-23"),
        "the last offscreen card must not fetch initially"
    );
    assert!(rt.find("marketplace-card-market-23").is_none());

    rt.update(|_, tx| tx.scroll_to_instant("settings-scroll", 0.0, 9999.0));
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    let scrolled = host.plugin_artwork_requests();
    assert!(
        scrolled
            .iter()
            .any(|request| request.plugin_id == "market-23"),
        "scrolling to the bottom should mount and fetch the last card"
    );
    assert!(rt.find("marketplace-card-market-23").is_some());
    assert!(scrolled.len() <= 24);

    rt.update(|_, tx| tx.scroll_to_instant("settings-scroll", 0.0, 0.0));
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        host.plugin_artwork_requests().len(),
        scrolled.len(),
        "scrolling back must not duplicate pending icon requests"
    );
}

#[test]
fn marketplace_icon_invalid_urls_fail_closed_without_host_requests() {
    let invalid = "https://user@example.com/icon.png";
    let registry =
        marketplace_registry_with_icons(&[("market-bad", Some(invalid)), ("market-plain", None)]);
    let (mut rt, host) = runtime();
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| s.finish_marketplace_registry_fetch(Ok(registry), tx));
    tap_key(&mut rt, "settings-plugin-subtab-marketplace");
    rt.frame(1.0 / 60.0);

    assert!(host.plugin_artwork_requests().is_empty());
    let key = crate::plugins::artwork::marketplace_icon_cache_key("market-bad", invalid);
    assert!(rt.state.plugins.marketplace.icon_failed.contains(&key));
    assert!(!rt.state.plugins.marketplace.icon_pending.contains(&key));
    assert_eq!(rt.state.plugins.marketplace.icon_failed.len(), 1);
    rt.update(|s, _tx| s.queue_marketplace_icon("market-bad"));
    assert!(host.plugin_artwork_requests().is_empty());
    assert_eq!(
        rt.state.plugins.marketplace.icon_failed.len(),
        1,
        "invalid URLs are negatively cached instead of retried on every mount"
    );
}

#[test]
fn marketplace_icon_fallback_cache_and_launcher_hide_are_independent() {
    use crate::plugins::artwork::{
        ArtworkLifecycle, MARKETPLACE_ARTWORK_GENERATION, PluginArtworkResult,
        marketplace_icon_cache_key,
    };

    let dir = tempfile::tempdir().unwrap();
    let plugins_dir = dir.path().join("plugins");
    let plugin_dir = plugins_dir.join("market-one");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    let png = crate::platform::png_util::encode_png(1, 1, &[0, 255, 0, 255]).unwrap();
    std::fs::write(plugin_dir.join("icon.png"), png).unwrap();
    let mut installed = installed_marketplace_plugin("market-one", "1.0.0", &plugins_dir);
    installed.manifest.icon = Some("icon.png".into());
    let (mut rt, _host) = runtime_with_discovered(vec![installed]);
    let icon_url = "https://cdn.example.com/market-one.png";
    let key = marketplace_icon_cache_key("market-one", icon_url);

    assert!(
        rt.state
            .marketplace_icon_for("market-one", Some(icon_url), false)
            .is_none(),
        "no registry or installed artwork means the monogram fallback"
    );
    assert!(
        std::ptr::eq(
            rt.state
                .marketplace_icon_for("market-one", Some(icon_url), true)
                .expect("installed fallback")
                .0,
            rt.state
                .plugin_icon_for("market-one", None)
                .expect("installed icon")
                .0,
        ),
        "installed artwork is used while the registry icon is absent"
    );

    rt.update(|s, tx| {
        s.plugins.marketplace.icon_pending.insert(key.clone());
        s.plugins.marketplace.icon_failed.insert(key.clone());
        s.finish_plugin_artwork(
            PluginArtworkResult {
                generation: MARKETPLACE_ARTWORK_GENERATION,
                lifecycle: ArtworkLifecycle::Marketplace,
                key: key.clone(),
                pixels: Some((1, 1, vec![255, 0, 0, 255])),
            },
            tx,
        );
    });
    assert!(rt.state.plugins.marketplace.icons.contains_key(&key));
    assert!(!rt.state.plugins.marketplace.icon_pending.contains(&key));
    assert!(!rt.state.plugins.marketplace.icon_failed.contains(&key));
    assert!(!rt.state.plugins.artwork.contains_key(&key));
    assert!(
        std::ptr::eq(
            rt.state
                .marketplace_icon_for("market-one", Some(icon_url), true)
                .expect("registry icon")
                .0,
            rt.state.plugins.marketplace.icons.get(&key).unwrap(),
        ),
        "loaded registry artwork wins over the installed fallback"
    );

    rt.update(|s, _tx| {
        s.plugins.artwork.insert(
            "plugin-view-art".into(),
            rune::Pixels::from_rgba(1, 1, vec![0, 0, 255, 255]),
        );
    });
    rt.update(|s, tx| s.hide(tx));
    assert!(
        rt.state.plugins.artwork.is_empty(),
        "launcher hide still clears plugin-view artwork"
    );
    assert!(
        rt.state.plugins.marketplace.icons.contains_key(&key),
        "launcher hide must not erase Marketplace icons while Settings remains open"
    );

    let later_key = marketplace_icon_cache_key("market-one", "https://cdn.example.com/later.png");
    rt.update(|s, tx| {
        s.finish_plugin_artwork(
            PluginArtworkResult {
                generation: MARKETPLACE_ARTWORK_GENERATION,
                lifecycle: ArtworkLifecycle::Marketplace,
                key: later_key.clone(),
                pixels: Some((1, 1, vec![255, 0, 0, 255])),
            },
            tx,
        );
    });
    assert!(
        rt.state.plugins.marketplace.icons.contains_key(&later_key),
        "Marketplace completion remains valid after a plugin-view generation bump"
    );
}
