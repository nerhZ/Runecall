use super::*;

#[test]
fn settings_directory_preference_grants_require_explicit_edit() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let vault_text = vault.display().to_string();
    let (mut rt, host) = runtime_with_discovered(vec![dir_pref_plugin_discovered()]);
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, "plugin-expand-dir-pref-demo");

    // Untouched save: the author default is persisted as a stored value (existing
    // draft-or-default behavior) but NO grant is recorded, so it cannot become a root.
    rt.update(|s, _tx| s.save_plugin_preferences("dir-pref-demo"));
    let writes = host.plugin_preference_writes();
    let (_, values, _, dir_grants) = writes.last().expect("preference write");
    assert_eq!(
        values.get("vault_path"),
        Some(&serde_json::Value::String("C:/author-default".into())),
        "untouched saves still persist the draft-or-default value"
    );
    assert!(
        dir_grants.is_empty(),
        "untouched save must record no directory grants"
    );
    assert!(host.plugin_dir_grants("dir-pref-demo").is_empty());

    // Explicit edit + save records the grant for exactly the edited key.
    rt.update(|s, _tx| {
        s.plugin_pref_text_mut("dir-pref-demo", "vault_path").text = vault_text.clone();
        s.save_plugin_preferences("dir-pref-demo");
    });
    let writes = host.plugin_preference_writes();
    let (_, _, _, dir_grants) = writes.last().expect("preference write");
    assert_eq!(
        dir_grants
            .get("vault_path")
            .map(|grant| grant.value.as_str()),
        Some(vault_text.as_str())
    );
    assert_eq!(
        dir_grants
            .get("vault_path")
            .map(|grant| grant.schema_hash.as_str()),
        Some(
            crate::plugins::directory_preference_schema_hash(
                &dir_pref_plugin_discovered().manifest.preferences[0]
            )
            .as_str()
        ),
        "the grant must be bound to the preference's current schema"
    );
    assert_eq!(
        host.plugin_dir_grants("dir-pref-demo").get("vault_path"),
        Some(&vault_text)
    );

    // A second untouched save records no new grant: the baseline moved to the saved
    // text, so re-saving without edits cannot re-launder anything.
    rt.update(|s, _tx| s.save_plugin_preferences("dir-pref-demo"));
    let writes = host.plugin_preference_writes();
    let (_, _, _, dir_grants) = writes.last().expect("preference write");
    assert!(
        dir_grants.is_empty(),
        "baseline updated after save; an untouched re-save records no grants"
    );

    // Clearing the field and saving revokes the grant.
    rt.update(|s, _tx| {
        s.plugin_pref_text_mut("dir-pref-demo", "vault_path").text = String::new();
        s.save_plugin_preferences("dir-pref-demo");
    });
    let writes = host.plugin_preference_writes();
    let (_, _, _, dir_grants) = writes.last().expect("preference write");
    assert_eq!(
        dir_grants
            .get("vault_path")
            .map(|grant| grant.value.as_str()),
        Some("")
    );
    assert!(
        !host
            .plugin_dir_grants("dir-pref-demo")
            .contains_key("vault_path"),
        "clearing the field revokes the grant"
    );
}

#[test]
fn settings_save_without_draft_records_no_grants() {
    let (mut rt, host) = runtime_with_discovered(vec![dir_pref_plugin_discovered()]);
    // No Settings session and no refreshed draft: saving persists the author default
    // as a value but must record no grant (there is no baseline to diff against).
    rt.update(|s, _tx| s.save_plugin_preferences("dir-pref-demo"));
    let writes = host.plugin_preference_writes();
    let (_, values, _, dir_grants) = writes.last().expect("preference write");
    assert_eq!(
        values.get("vault_path"),
        Some(&serde_json::Value::String("C:/author-default".into()))
    );
    assert!(
        dir_grants.is_empty(),
        "no draft means no edits, so no grants can be recorded"
    );
    assert!(host.plugin_dir_grants("dir-pref-demo").is_empty());
}

#[test]
fn settings_mutation_created_draft_cannot_launder_author_default_into_grant() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let vault_text = vault.display().to_string();
    // The author default points at an EXISTING directory (the round-3 review repro
    // condition): if provenance were based on map presence, saving would record this
    // default as a user-selection grant.
    let mut plugin = dir_pref_with_unrelated_field_plugin_discovered();
    plugin.manifest.preferences[0].default = Some(serde_json::Value::String(vault_text.clone()));
    let (mut rt, host) = runtime_with_discovered(vec![plugin]);

    // No Settings session: mutating an UNRELATED field creates a baseline-less draft
    // through or_default; saving must not grant the directory preference.
    rt.update(|s, _tx| {
        s.plugin_pref_text_mut("dir-pref-multi", "note").text = "hello".into();
        s.save_plugin_preferences("dir-pref-multi");
    });
    let writes = host.plugin_preference_writes();
    let (_, values, _, dir_grants) = writes.last().expect("preference write");
    assert_eq!(
        values.get("note"),
        Some(&serde_json::Value::String("hello".into())),
        "the unrelated edit is persisted"
    );
    assert_eq!(
        values.get("vault_path"),
        Some(&serde_json::Value::String(vault_text.clone())),
        "draft-or-default persistence is unchanged"
    );
    assert!(
        dir_grants.is_empty(),
        "a mutation-created draft has no refreshed baseline, so no grant can be recorded"
    );
    assert!(host.plugin_dir_grants("dir-pref-multi").is_empty());

    // The explicit confirm action must also refuse without a refreshed baseline, even
    // when the root status says a confirmation is awaited.
    rt.update(|s, _tx| {
        s.plugins.settings.fs_root_statuses.insert(
            "dir-pref-multi".into(),
            vec![crate::plugins::PluginFsRootStatus {
                variable: "PREF_VAULT_PATH".into(),
                preference_key: Some("vault_path".into()),
                status: crate::plugins::PluginFsRootStatusKind::AwaitingConfirmation,
            }],
        );
        s.confirm_plugin_directory_preference("dir-pref-multi", "vault_path");
    });
    assert!(
        host.plugin_dir_grants("dir-pref-multi").is_empty(),
        "confirming from a baseline-less draft must refuse"
    );
    assert!(
        rt.state
            .settings_ui
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text.contains("Open the plugin's Preferences")),
        "the refusal must be actionable: {:?}",
        rt.state.settings_ui.notice
    );
}

#[test]
fn settings_confirm_access_completes_prefilled_value_reconsent() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let vault_text = vault.display().to_string();
    let (mut rt, host) = runtime_with_discovered(vec![dir_pref_plugin_discovered()]);

    // Stage the post-kind-change state: a stored value V exists but no grant (the
    // prior grant was revoked by the schema change). Saving without a Settings
    // session persists V but records no grant.
    rt.update(|s, _tx| {
        s.plugin_pref_text_mut("dir-pref-demo", "vault_path").text = vault_text.clone();
        s.save_plugin_preferences("dir-pref-demo");
    });
    assert!(
        host.plugin_dir_grants("dir-pref-demo").is_empty(),
        "staging save has no refreshed baseline, so it records no grant"
    );

    // The host reports the root as awaiting confirmation (stored value, no grant).
    host.set_plugin_fs_root_statuses(
        "dir-pref-demo",
        vec![crate::plugins::PluginFsRootStatus {
            variable: "PREF_VAULT_PATH".into(),
            preference_key: Some("vault_path".into()),
            status: crate::plugins::PluginFsRootStatusKind::AwaitingConfirmation,
        }],
    );

    // Opening Settings refreshes the draft: baseline = V and the field is pre-filled
    // with V, exactly the state after an approved kind change.
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);

    // An untouched save still records no grant (fail closed): the pre-filled value
    // equals the refreshed baseline.
    rt.update(|s, _tx| s.save_plugin_preferences("dir-pref-demo"));
    let writes = host.plugin_preference_writes();
    let (_, _, _, dir_grants) = writes.last().expect("preference write");
    assert!(
        dir_grants.is_empty(),
        "re-saving the pre-filled value without editing must not grant"
    );

    // The explicit Confirm access action completes the re-consent for exactly the
    // pre-filled value, without requiring a meaningless edit.
    rt.update(|s, _tx| s.confirm_plugin_directory_preference("dir-pref-demo", "vault_path"));
    let writes = host.plugin_preference_writes();
    let (_, values, _, dir_grants) = writes.last().expect("preference write");
    assert_eq!(
        values.get("vault_path"),
        Some(&serde_json::Value::String(vault_text.clone()))
    );
    assert_eq!(
        dir_grants
            .get("vault_path")
            .map(|grant| grant.value.as_str()),
        Some(vault_text.as_str()),
        "confirm records a grant for the pre-filled value"
    );
    assert_eq!(
        host.plugin_dir_grants("dir-pref-demo").get("vault_path"),
        Some(&vault_text)
    );

    // Once the root is configured, a second confirm click is a no-op rather than a
    // re-grant path.
    rt.update(|s, _tx| {
        s.plugins.settings.fs_root_statuses.insert(
            "dir-pref-demo".into(),
            vec![crate::plugins::PluginFsRootStatus {
                variable: "PREF_VAULT_PATH".into(),
                preference_key: Some("vault_path".into()),
                status: crate::plugins::PluginFsRootStatusKind::Configured(
                    std::fs::canonicalize(&vault).unwrap(),
                ),
            }],
        );
    });
    let writes_before = host.plugin_preference_writes().len();
    rt.update(|s, _tx| s.confirm_plugin_directory_preference("dir-pref-demo", "vault_path"));
    assert_eq!(
        host.plugin_preference_writes().len(),
        writes_before,
        "confirm is only offered for roots awaiting confirmation"
    );
}

#[test]
fn reload_plugins_revokes_grants_when_manifest_schema_changes() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let vault_text = vault.display().to_string();
    let paths = StatePaths {
        plugins_dir: Some(dir.path().join("plugins")),
        plugin_cache_dir: Some(dir.path().join("cache")),
        plugin_secrets_dir: Some(dir.path().join("secrets")),
        plugin_index_dir: Some(dir.path().join("index")),
        plugin_prefs_dir: Some(dir.path().join("prefs")),
        ..StatePaths::default()
    };
    let v1 = dir_pref_plugin_discovered();
    let (mut rt, host) = runtime_with_paths_and_discovered(paths, vec![v1.clone()]);
    let store = crate::plugins::store::PluginStore::new(
        crate::plugins::PluginPaths::from_state_paths(&rt.state.paths),
    );
    let plugin_id = "dir-pref-demo";
    let v1_hash = crate::plugins::directory_preference_schema_hash(&v1.manifest.preferences[0]);

    // Seed a stored value and a schema-bound grant in the real store, as an explicit
    // user selection under v1 would.
    store
        .prefs_set(
            plugin_id,
            "vault_path",
            serde_json::json!(vault_text.clone()),
        )
        .unwrap();
    store
        .dir_grant_set(plugin_id, "vault_path", &vault_text, &v1_hash)
        .unwrap();
    assert_eq!(store.load_dir_grants(plugin_id).unwrap().len(), 1);

    // v2 changes the kind to text. Reloading - which happens at startup and after
    // every approved install/update - must revoke the grant even though no permission
    // check ran under v2.
    let mut v2 = v1.clone();
    v2.manifest.preferences[0].kind = runecall_plugin_proto::manifest::PreferenceKind::Text;
    host.set_discovered_plugins(vec![v2], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    assert!(
        store.load_dir_grants(plugin_id).unwrap().is_empty(),
        "reload under a changed schema must revoke the prior grant"
    );

    // v3 restores the original directory schema: the directory -> text -> directory
    // round trip must not reactivate the old grant.
    host.set_discovered_plugins(vec![v1.clone()], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    assert!(
        store.load_dir_grants(plugin_id).unwrap().is_empty(),
        "a kind round trip across reloads must not reactivate the old grant"
    );

    // A secret-flag change revokes on reload as well, and flipping back stays closed.
    store
        .dir_grant_set(plugin_id, "vault_path", &vault_text, &v1_hash)
        .unwrap();
    let mut v2_secret = v1.clone();
    v2_secret.manifest.preferences[0].secret = true;
    host.set_discovered_plugins(vec![v2_secret], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    assert!(
        store.load_dir_grants(plugin_id).unwrap().is_empty(),
        "reload under a secret-flag change must revoke the prior grant"
    );
    host.set_discovered_plugins(vec![v1.clone()], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    assert!(
        store.load_dir_grants(plugin_id).unwrap().is_empty(),
        "a secret-flag round trip across reloads must not reactivate the old grant"
    );

    // A reload under the UNCHANGED schema keeps a matching grant (no false revocation).
    store
        .dir_grant_set(plugin_id, "vault_path", &vault_text, &v1_hash)
        .unwrap();
    host.set_discovered_plugins(vec![v1.clone()], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    assert_eq!(
        store.load_dir_grants(plugin_id).unwrap().len(),
        1,
        "an unchanged schema must keep the grant"
    );
}
/// Minimal PluginHostServices stub: only fs_vars/now_unix are exercised by the
/// fs_read dispatch path under test; everything else fails loudly or no-ops.
struct StubPluginServices;

impl crate::plugins::host::PluginHostServices for StubPluginServices {
    fn http_fetch(
        &self,
        _params: &runecall_plugin_proto::rpc::HttpFetchParams,
    ) -> Result<runecall_plugin_proto::rpc::HttpFetchResult, String> {
        Err("http_fetch unavailable in tests".to_owned())
    }
    fn oauth_authorize(
        &self,
        _plugin_id: &str,
        _params: &runecall_plugin_proto::rpc::OAuthAuthorizeParams,
    ) -> Result<runecall_plugin_proto::rpc::OAuthTokenResult, String> {
        Err("oauth unavailable in tests".to_owned())
    }
    fn oauth_token(
        &self,
        _plugin_id: &str,
        _params: &runecall_plugin_proto::rpc::OAuthTokenParams,
    ) -> Result<Option<runecall_plugin_proto::rpc::OAuthTokenResult>, String> {
        Err("oauth unavailable in tests".to_owned())
    }
    fn open_uri(&self, _uri: &str) -> Result<(), String> {
        Err("open_uri unavailable in tests".to_owned())
    }
    fn clipboard_copy(&self, _text: &str, _conceal: bool) -> Result<(), String> {
        Err("clipboard unavailable in tests".to_owned())
    }
    fn clipboard_paste(&self, _text: &str) -> Result<(), String> {
        Err("clipboard unavailable in tests".to_owned())
    }
    fn clipboard_read(&self) -> Result<Option<String>, String> {
        Err("clipboard unavailable in tests".to_owned())
    }
    fn hud_show(&self, _title: &str, _body: &str) -> Result<(), String> {
        Ok(())
    }
    fn registry_read(&self, _key: &str, _value_name: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn on_ui_render(&self, _plugin_id: &str, _frame: runecall_plugin_proto::ui::RenderFrame) {}
    fn on_index_replaced(
        &self,
        _plugin_id: &str,
        _entries: Vec<runecall_plugin_proto::rpc::IndexEntry>,
    ) {
    }
    fn fs_vars(&self) -> HashMap<String, std::path::PathBuf> {
        HashMap::new()
    }
    fn now_unix(&self) -> u64 {
        0
    }
}

#[test]
fn reload_plugins_signature_covers_preference_only_changes() {
    let (mut rt, host) = runtime_with_discovered(vec![dir_pref_plugin_discovered()]);
    let base = dir_pref_plugin_discovered();
    let before = reload_request_count(&host);
    let mut reload_with = |plugin: crate::plugins::DiscoveredPlugin| {
        host.set_discovered_plugins(vec![plugin], Vec::new());
        rt.update(|s, _tx| s.reload_plugins());
    };

    // Unchanged manifest (preferences identical): no Reload.
    reload_with(base.clone());
    assert_eq!(
        reload_request_count(&host),
        before,
        "unchanged preferences must not reload workers"
    );

    // Default-only change: Reload sent (round-5 residual L-1 fix).
    let mut default_only = base.clone();
    default_only.manifest.preferences[0].default =
        Some(serde_json::Value::String("C:/new-default".into()));
    reload_with(default_only.clone());
    assert_eq!(
        reload_request_count(&host),
        before + 1,
        "a default-only preference change must reload the worker"
    );

    // Re-applying the identical manifest: no additional Reload.
    reload_with(default_only.clone());
    assert_eq!(
        reload_request_count(&host),
        before + 1,
        "identical preferences must not cause repeated reloads"
    );

    // Secret-flag-only change (still a directory preference).
    let mut secret_only = default_only.clone();
    secret_only.manifest.preferences[0].secret = true;
    reload_with(secret_only.clone());
    assert_eq!(
        reload_request_count(&host),
        before + 2,
        "a secret-flag-only preference change must reload the worker"
    );

    // Kind-only change.
    let mut kind_only = secret_only.clone();
    kind_only.manifest.preferences[0].kind = runecall_plugin_proto::manifest::PreferenceKind::Text;
    reload_with(kind_only.clone());
    assert_eq!(
        reload_request_count(&host),
        before + 3,
        "a kind-only preference change must reload the worker"
    );

    // Existing signature behavior intact: version, permissions, command count.
    let mut version_bump = kind_only.clone();
    version_bump.manifest.version = "0.2.0".into();
    reload_with(version_bump.clone());
    assert_eq!(
        reload_request_count(&host),
        before + 4,
        "version changes must still reload"
    );

    let mut perms = version_bump.clone();
    perms.manifest.permissions.fs_read.push("$HOME".into());
    reload_with(perms.clone());
    assert_eq!(
        reload_request_count(&host),
        before + 5,
        "permission changes must still reload"
    );

    let mut cmds = perms.clone();
    let mut extra = cmds.manifest.commands[0].clone();
    extra.id = "run2".into();
    cmds.manifest.commands.push(extra);
    reload_with(cmds);
    assert_eq!(
        reload_request_count(&host),
        before + 6,
        "command count changes must still reload"
    );
}

#[test]
fn dev_folder_default_only_change_reload_honors_reconsent() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::write(vault.join("note.md"), "alpha").unwrap();
    let vault_text = vault.display().to_string();
    let paths = StatePaths {
        plugins_dir: Some(dir.path().join("plugins")),
        plugin_cache_dir: Some(dir.path().join("cache")),
        plugin_secrets_dir: Some(dir.path().join("secrets")),
        plugin_index_dir: Some(dir.path().join("index")),
        plugin_prefs_dir: Some(dir.path().join("prefs")),
        ..StatePaths::default()
    };
    let plugin_id = "dir-pref-demo";
    // M1: dev plugin with a directory preference (default D1), version 0.1.0.
    let m1 = dir_pref_plugin_discovered();
    let (mut rt, host) = runtime_with_paths_and_discovered(paths, vec![m1.clone()]);
    let plugin_paths = crate::plugins::PluginPaths::from_state_paths(&rt.state.paths);
    let store = crate::plugins::store::PluginStore::new(plugin_paths.clone());
    let services = StubPluginServices;
    let h_m1 = crate::plugins::directory_preference_schema_hash(&m1.manifest.preferences[0]);

    // 1. Initial explicit consent under M1 (modeled as persisted by RealHost):
    //    a worker session carrying M1 honors it with a real fs_read request.
    store
        .prefs_set(
            plugin_id,
            "vault_path",
            serde_json::json!(vault_text.clone()),
        )
        .unwrap();
    store
        .dir_grant_set(plugin_id, "vault_path", &vault_text, &h_m1)
        .unwrap();
    let session_m1 = worker_session(&m1, &plugin_paths);
    let ok = session_m1.handle_host_request(
        host_fs_read_request(1, "$PREF_VAULT_PATH/note.md"),
        &services,
    );
    assert!(
        ok.error.is_none(),
        "the M1-bound grant must allow reads under M1: {:?}",
        ok.error
    );

    // 2. Dev-folder iteration: edit ONLY the preference default (M2); version,
    //    permissions, and commands are unchanged. Reload Plugins must notify workers.
    let mut m2 = m1.clone();
    m2.manifest.preferences[0].default = Some(serde_json::Value::String("C:/new-default".into()));
    let h_m2 = crate::plugins::directory_preference_schema_hash(&m2.manifest.preferences[0]);
    assert_ne!(h_m1, h_m2);
    let before = reload_request_count(&host);
    host.set_discovered_plugins(vec![m2.clone()], Vec::new());
    rt.update(|s, _tx| s.reload_plugins());
    assert_eq!(
        reload_request_count(&host),
        before + 1,
        "a default-only preference change must send Reload so workers drop the stale M1 manifest"
    );
    // Reload-driven revocation removed the M1-bound grant from the store:
    assert!(store.load_dir_grants(plugin_id).unwrap().is_empty());

    // 3. Re-consent under M2 through the real Confirm access code path. The fake
    //    host reports the stored value and an AwaitingConfirmation status.
    host.set_plugin_preferences(
        plugin_id,
        std::collections::BTreeMap::from([(
            "vault_path".to_owned(),
            serde_json::json!(vault_text.clone()),
        )]),
    );
    host.set_plugin_fs_root_statuses(
        plugin_id,
        vec![crate::plugins::PluginFsRootStatus {
            variable: "PREF_VAULT_PATH".into(),
            preference_key: Some("vault_path".into()),
            status: crate::plugins::PluginFsRootStatusKind::AwaitingConfirmation,
        }],
    );
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, _tx| s.confirm_plugin_directory_preference(plugin_id, "vault_path"));
    let writes = host.plugin_preference_writes();
    let (_, values, _, grants) = writes.last().expect("confirm write");
    assert_eq!(
        values.get("vault_path"),
        Some(&serde_json::json!(vault_text.clone()))
    );
    assert_eq!(
        grants
            .get("vault_path")
            .map(|grant| grant.schema_hash.as_str()),
        Some(h_m2.as_str()),
        "Confirm access must bind the grant to the CURRENT (M2) schema"
    );
    assert_eq!(
        host.plugin_dir_grants(plugin_id).get("vault_path"),
        Some(&vault_text)
    );

    // 4. Persist the confirmed grant exactly as RealHost.write_plugin_preferences
    //    does, and verify the shared status computation shows Configured.
    store
        .dir_grant_set(plugin_id, "vault_path", &vault_text, &h_m2)
        .unwrap();
    let stored = store
        .load_stored_non_secret_preferences(plugin_id, &m2.manifest.preferences)
        .unwrap();
    let grants_now = store.load_dir_grants(plugin_id).unwrap();
    let statuses = crate::plugins::preference_fs_root_statuses(
        &m2.manifest.preferences,
        &m2.manifest.permissions.fs_read,
        &stored,
        &grants_now,
    );
    assert_eq!(
        statuses[0].status,
        crate::plugins::PluginFsRootStatusKind::Configured(std::fs::canonicalize(&vault).unwrap()),
        "Settings must show the re-consented root as Configured"
    );

    // 5. The reloaded worker (session built from the CURRENT app-state manifest,
    //    which is M2 after the Reload) honors the re-consent with a real fs_read.
    let current = rt
        .state
        .plugins
        .installed
        .iter()
        .find(|plugin| plugin.manifest.id == plugin_id)
        .expect("plugin discovered")
        .clone();
    assert_eq!(
        current.manifest.preferences[0].default, m2.manifest.preferences[0].default,
        "app state must carry the M2 manifest after reload"
    );
    let session_m2 = worker_session(&current, &plugin_paths);
    let ok = session_m2.handle_host_request(
        host_fs_read_request(2, "$PREF_VAULT_PATH/note.md"),
        &services,
    );
    assert!(
        ok.error.is_none(),
        "the reloaded worker must honor the M2 re-consent: {:?}",
        ok.error
    );
    let content: runecall_plugin_proto::rpc::FsReadTextResult =
        serde_json::from_value(ok.result.expect("result")).unwrap();
    assert_eq!(content.content, "alpha");

    // 6. A worker still holding the stale M1 manifest denies the same request
    //    (fail closed) - the pre-fix behavior that the Reload in step 2 prevents.
    let stale = worker_session(&m1, &plugin_paths);
    let denied = stale.handle_host_request(
        host_fs_read_request(3, "$PREF_VAULT_PATH/note.md"),
        &services,
    );
    assert!(
        denied.error.is_some(),
        "a stale M1 worker must fail closed against the M2-bound grant"
    );
}

#[test]
fn settings_preference_save_invalidates_artwork_and_preserves_view_state() {
    let (mut rt, host) = runtime_with_discovered(vec![dir_pref_plugin_discovered()]);
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
        // Simulate cached, pending, and failed artwork plus preserved view state.
        s.plugins.artwork.insert(
            "cached".into(),
            rune::Pixels::from_rgba(1, 1, vec![255, 0, 0, 255]),
        );
        s.plugins.artwork_pending.insert("pending".into());
        s.plugins.artwork_failed.insert("failed".into());
        s.plugins.marketplace.icons.insert(
            "market-cached".into(),
            rune::Pixels::from_rgba(1, 1, vec![255, 0, 0, 255]),
        );
        s.plugins
            .marketplace
            .icon_pending
            .insert("market-pending".into());
        s.plugins
            .marketplace
            .icon_failed
            .insert("market-failed".into());
        s.plugins
            .marketplace
            .icon_monochrome
            .insert("market-cached".into());
        s.plugins.view = Some(crate::plugins::ui_state::PluginViewState::default());
        s.plugins
            .view
            .as_mut()
            .unwrap()
            .form_edits
            .insert("field".into(), rune::TextEdit::new("draft text"));
    });
    let generation_before = rt.state.plugins.artwork_generation;

    rt.update(|s, _tx| s.save_plugin_preferences("dir-pref-demo"));

    assert!(rt.state.plugins.artwork.is_empty(), "success cache cleared");
    assert!(
        rt.state.plugins.artwork_pending.is_empty(),
        "pending cleared"
    );
    assert!(
        rt.state.plugins.artwork_failed.is_empty(),
        "failure cache cleared"
    );
    assert!(
        rt.state
            .plugins
            .marketplace
            .icons
            .contains_key("market-cached")
            && rt
                .state
                .plugins
                .marketplace
                .icon_monochrome
                .contains("market-cached")
            && rt
                .state
                .plugins
                .marketplace
                .icon_pending
                .contains("market-pending")
            && rt
                .state
                .plugins
                .marketplace
                .icon_failed
                .contains("market-failed"),
        "plugin preference invalidation must not erase independent Marketplace artwork"
    );
    assert_eq!(
        rt.state.plugins.artwork_generation,
        generation_before.wrapping_add(1),
        "generation bumped so in-flight results are discarded"
    );
    assert_eq!(
        host.plugin_artwork_cancels().last(),
        Some(&generation_before.wrapping_add(1)),
        "in-flight artwork loads cancelled with the new generation"
    );
    // Preserved forms and view state survive the invalidation.
    assert_eq!(
        rt.state
            .plugins
            .view
            .as_ref()
            .and_then(|view| view.form_edits.get("field"))
            .map(|edit| edit.text.as_str()),
        Some("draft text"),
        "form drafts are preserved across preference saves"
    );
    assert!(
        rt.state.plugins.view.is_some(),
        "plugin view state preserved"
    );
}

#[test]
fn settings_shows_pref_root_resolution_status() {
    let (mut rt, host) = runtime_with_discovered(vec![dir_pref_plugin_discovered()]);
    host.set_plugin_fs_root_statuses(
        "dir-pref-demo",
        vec![crate::plugins::PluginFsRootStatus {
            variable: "PREF_VAULT_PATH".into(),
            preference_key: Some("vault_path".into()),
            status: crate::plugins::PluginFsRootStatusKind::AwaitingConfirmation,
        }],
    );
    rt.update(|s, tx| {
        s.open_settings_window(Some(crate::model::SettingsTab::Plugins), tx);
    });
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, "plugin-expand-dir-pref-demo");
    assert!(
        rt.find("plugin-fs-root-dir-pref-demo-PREF_VAULT_PATH")
            .is_some(),
        "Settings shows the $PREF_ root status row"
    );
}
