use super::*;

#[test]
fn commands_file_changes_hot_reload_and_keep_last_good_on_error() {
    let (mut rt, _host) = runtime();
    let dir = tempfile::tempdir().unwrap();
    let commands = dir.path().join("commands.toml");
    std::fs::write(
        &commands,
        "[[commands]]\nname = \"Fresh command\"\naction = { type = \"url\", url = \"https://example.com/fresh\" }\n",
    )
    .unwrap();
    rt.update(|s, _| {
        s.paths.commands = Some(commands.clone());
        s.on_commands_file_changed();
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .catalog
            .data
            .commands
            .iter()
            .any(|c| c.name == "Fresh command")
    );
    // Searchable without a manual reload.
    rt.update(|s, _| s.set_query_text("fresh"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "Fresh command");

    // Broken edit: last-good catalogue survives and the parse issue is surfaced.
    std::fs::write(&commands, "commands = 7\n").unwrap();
    rt.update(|s, _| s.on_commands_file_changed());
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .catalog
            .data
            .commands
            .iter()
            .any(|c| c.name == "Fresh command")
    );
    assert!(!rt.state.catalog.data.issues.is_empty());
    assert!(rt.find("issues").is_some());

    // Fixed file: issue clears and catalogue updates.
    std::fs::write(&commands, "# intentionally empty\n").unwrap();
    rt.update(|s, _| s.on_commands_file_changed());
    rt.frame(1.0 / 60.0);
    assert!(rt.state.catalog.data.commands.is_empty());
    assert!(rt.state.catalog.data.issues.is_empty());
    assert!(rt.find("issues").is_none());
}

#[test]
fn converter_cards_copy_results_and_render_prominently() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "10 km to mi");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    assert_eq!(rt.state.search.results[0].title, "6.2137 mi");
    assert_eq!(rt.state.search.results[0].subtitle, "10 km to mi");
    rt.frame(1.0 / 60.0);
    let card = rt.presented("list-0").expect("calculator card laid out").0;
    assert!(
        (card[3] - theme::CALC_CARD_HEIGHT).abs() < 0.8,
        "calculator card is taller than a normal row: {}",
        card[3]
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied(), vec!["6.2137 mi".to_owned()]);
    assert_eq!(host.huds()[0].0, "Copied result");
    assert!(!rt.state.visible);

    let (mut rt, _host) = runtime();
    paste(&mut rt, "#7c88ff to rgb");
    assert_eq!(rt.state.search.results[0].title, "rgb(124, 136, 255)");

    for (query, hex, rgba) in [
        ("purple", "#800080", [128, 0, 128, 255]),
        ("yellowgreen", "#9ACD32", [154, 205, 50, 255]),
        ("yellow green", "#9ACD32", [154, 205, 50, 255]),
    ] {
        let (mut rt, _host) = runtime();
        paste(&mut rt, query);
        assert_eq!(
            rt.state.search.results[0].kind,
            RowKind::Calculator,
            "{query}"
        );
        assert_eq!(rt.state.search.results[0].title, hex, "{query}");
        let eval = rt.state.search.results[0]
            .eval
            .as_ref()
            .expect("named colour should produce an evaluation card");
        assert_eq!(eval.module, crate::eval::EvalModule::Color, "{query}");
        assert!(
            matches!(
                &eval.visual,
                Some(crate::eval::VisualMetadata::ColorSwatch { rgba: got, hex: got_hex, .. })
                    if *got == rgba && got_hex.eq_ignore_ascii_case(hex)
            ),
            "{query} should render a matching colour swatch"
        );
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("list-0").is_some(), "{query}");
    }

    let (mut rt, host) = runtime();
    paste(&mut rt, "yellow green");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.copied(), vec!["#9ACD32".to_owned()]);
    let (mut rt, _host) = runtime();
    paste(&mut rt, "1700000000 to utc");
    assert_eq!(rt.state.search.results[0].title, "2023-11-14 22:13:20 UTC");
    let (mut rt, _host) = runtime();
    paste(&mut rt, "14:30 utc to jst");
    assert!(rt.state.search.results[0].title.contains("23:30"));
}
