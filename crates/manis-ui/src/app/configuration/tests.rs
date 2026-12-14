use manis_core::NodeWorkspaceState;

use super::{
    ConfigurationSection, Language, MANUAL_RULES_EXPANSION_KEY, ManualRuleKeyboardAction,
    manual_rule_keyboard_action_for, rule_group_is_open, rule_source_expansion_key,
    source_update_label,
};

#[gpui::test]
fn rule_group_secondary_click_does_not_focus_expand_or_edit(cx: &mut gpui::TestAppContext) {
    use crate::manual_rule::{ManualRule, ManualRuleKind};
    use gpui::{AppContext as _, MouseButton, MouseDownEvent, MouseUpEvent};
    cx.update(crate::init);
    let mut app = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            let mut app = super::ManisApp::with_fixture_controller("http://127.0.0.1:1");
            app.primary_workspace = manis_core::PrimaryWorkspace::RoutingRules;
            app.topology.rules_view = crate::app::WorkspaceViewMode::List;
            app.manual_rules =
                vec![ManualRule::parse(ManualRuleKind::Host, "example.com", "DIRECT").unwrap()];
            app.node_workspace.toggle_group(MANUAL_RULES_EXPANSION_KEY);
            app
        });
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.unwrap();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let bounds = cx
        .debug_bounds("rule-group-toggle-routing-manual-rules")
        .unwrap();
    let initial_focus = cx.update(|window, cx| window.focused(cx));
    for button in [MouseButton::Right, MouseButton::Middle] {
        cx.simulate_event(MouseDownEvent {
            button,
            position: bounds.center(),
            ..Default::default()
        });
        cx.simulate_event(MouseUpEvent {
            button,
            position: bounds.center(),
            ..Default::default()
        });
    }
    cx.update(|window, cx| assert_eq!(window.focused(cx), initial_focus));
    app.read_with(cx, |app, _| {
        assert!(
            app.node_workspace
                .is_group_collapsed(MANUAL_RULES_EXPANSION_KEY)
        );
        assert!(!app.manual_rule_editor.state.is_open());
    });
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    app.read_with(cx, |app, _| {
        assert!(
            !app.node_workspace
                .is_group_collapsed(MANUAL_RULES_EXPANSION_KEY)
        );
    });
}

#[gpui::test]
fn a_local_rule_group_renders_its_own_header_controls_and_rules(cx: &mut gpui::TestAppContext) {
    use crate::manual_rule::{ManualRule, ManualRuleKind};
    use gpui::AppContext as _;
    cx.update(crate::init);
    let mut app = None;
    let group = crate::mihomo::LocalRoutingRuleGroup {
        id: "local-rule-test".to_owned(),
        name: "Streaming".to_owned(),
        target_policy: manis_profile::Name::parse("DIRECT").expect("target"),
        enabled: true,
        rules: vec![
            ManualRule::parse(ManualRuleKind::HostSuffix, "stream.example", "DIRECT")
                .expect("rule"),
        ],
    };
    let (_, cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            let mut app = super::ManisApp::with_fixture_controller("http://127.0.0.1:1");
            app.primary_workspace = manis_core::PrimaryWorkspace::RoutingRules;
            app.topology.rules_view = crate::app::WorkspaceViewMode::List;
            app.local_rule_groups = vec![group];
            app
        });
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.unwrap();
    cx.update(|window, cx| window.draw(cx).clear(cx));

    for selector in [
        "rule-group-toggle-routing-rule-source:local-rule-test",
        "drag-rule-group-local-rule-test",
        "local-rule-group-enabled-local-rule-test",
        "local-rule-group-edit-0",
        "local-rule-group-remove-0",
        "local-routing-rule-0-0",
        "local-rule-group-add-rule-0",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector}");
    }
    app.read_with(cx, |app, _| {
        assert!(
            !app.node_workspace
                .is_group_collapsed("routing-rule-source:local-rule-test")
        );
    });
}

#[test]
fn configuration_starts_at_the_first_directory_section() {
    assert_eq!(
        ConfigurationSection::default(),
        ConfigurationSection::ALL[0]
    );
}

#[test]
fn rule_source_rename_saves_offline_and_survives_restart() {
    let store =
        std::env::temp_dir().join(format!("manis-rule-source-rename-{}", std::process::id()));
    let url = "https://127.0.0.1:1/rules.list";
    let source = crate::mihomo::save_qx_rule_source_in(
        &store,
        url,
        "DIRECT",
        "DOMAIN-SUFFIX,example.com,DIRECT\n",
    )
    .expect("save source fixture")
    .into_source();
    let app = super::ManisApp::with_fixture_controller_and_subscription_store(
        "http://127.0.0.1:1",
        store.clone(),
    );
    let outcome = super::save_qx_rule_source(
        &app.runtime,
        &store,
        &super::QxRuleSaveRequest {
            url: url.to_owned(),
            name: "  工作规则  ".to_owned(),
            target: "DIRECT".to_owned(),
            editing_id: Some(source.id.clone()),
            refresh_interval: source.refresh_interval,
        },
    )
    .unwrap_or_else(|_| panic!("renaming cached rules must not access the closed network port"));
    let super::ImportQxRuleSuccess::Imported { stored, .. } = outcome else {
        panic!("rename must save successfully");
    };
    assert_eq!(stored.name.as_deref(), Some("工作规则"));
    assert_eq!(stored.id, source.id);
    assert_eq!(stored.content, source.content);
    assert_eq!(
        stored.last_successful_update_unix_secs,
        source.last_successful_update_unix_secs
    );
    let restored = super::ManisApp::with_fixture_controller_and_subscription_store(
        "http://127.0.0.1:1",
        store.clone(),
    );
    assert_eq!(restored.rule_sources.sources, vec![stored.clone()]);
    assert_eq!(
        super::ManisApp::qx_rule_source_name(&stored, 0, Language::SimplifiedChinese),
        "工作规则"
    );
    std::fs::remove_dir_all(store).expect("remove fixture");
}

#[gpui::test]
fn rule_source_name_editor_prefills_and_discards_unsaved_changes(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext as _;
    let store = std::env::temp_dir().join(format!("manis-rule-name-editor-{}", std::process::id()));
    let source = crate::mihomo::save_qx_rule_source_in(
        &store,
        "https://127.0.0.1:1/rules.list",
        "DIRECT",
        "DOMAIN,example.com,DIRECT\n",
    )
    .expect("save fixture")
    .into_source();
    crate::mihomo::update_qx_rule_source_name_in(&store, &source.id, "我的规则")
        .expect("name fixture");
    cx.update(crate::init);
    let mut app = None;
    let (_, window_cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            super::ManisApp::with_fixture_controller_and_subscription_store(
                "http://127.0.0.1:1",
                store.clone(),
            )
        });
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");
    window_cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        app.update(cx, |app, cx| {
            app.open_qx_rule_editor(source.id.clone(), cx);
            let name = app.inputs.qx_rule_name.clone().expect("name input");
            assert_eq!(name.read(cx).value(), "我的规则");
            name.update(cx, |input, cx| {
                input.set_value_without_event("未保存名称", cx);
            });
            app.close_qx_rule_editor(cx);
            app.open_qx_rule_editor(source.id.clone(), cx);
            assert_eq!(name.read(cx).value(), "我的规则");
            app.open_new_qx_rule_editor(cx);
            assert_eq!(name.read(cx).value(), "");
            assert_eq!(
                app.rule_sources.sources[0].name.as_deref(),
                Some("我的规则")
            );
        });
    });
    std::fs::remove_dir_all(store).expect("remove fixture");
}

#[test]
fn configuration_directory_follows_variable_height_sections_in_both_directions() {
    use super::settings::navigation::configuration_section_at_scroll;
    use gpui::px;

    let tops = [120.0, 480.0, 720.0, 960.0, 1_450.0, 1_900.0].map(px);
    for (offset, expected) in [
        (120.0, ConfigurationSection::General),
        (478.0, ConfigurationSection::General),
        (480.0, ConfigurationSection::Runtime),
        (720.0, ConfigurationSection::Tailscale),
        (1_200.0, ConfigurationSection::ProxySources),
        (1_500.0, ConfigurationSection::RuleSources),
        (1_900.0, ConfigurationSection::Updates),
        (500.0, ConfigurationSection::Runtime),
        (120.0, ConfigurationSection::General),
    ] {
        assert_eq!(
            configuration_section_at_scroll(&tops, px(offset), false),
            expected
        );
    }
    assert_eq!(
        configuration_section_at_scroll(&tops, px(1_600.0), true),
        ConfigurationSection::Updates,
        "the last short section is active when the viewport reaches the bottom",
    );
}

#[gpui::test]
fn configuration_renders_one_scroll_document_and_directory_jumps_to_sections(
    cx: &mut gpui::TestAppContext,
) {
    use super::ManisApp;
    use gpui::{AppContext as _, ScrollDelta, ScrollEvent, point, px};
    use manis_core::PrimaryWorkspace;

    cx.update(crate::init);
    let mut app = None;
    let (_, window_cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| ManisApp::with_fixture_controller("http://127.0.0.1:9090"));
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");
    window_cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            assert_eq!(app.primary_workspace, PrimaryWorkspace::Nodes);
            app.primary_workspace = PrimaryWorkspace::Configuration;
            // Expand both collapsible source cards so the 5-section document overflows the
            // default test viewport and exercises directory jumping + wheel scrolling.
            app.expand_settings_disclosure(
                super::settings::SettingsDisclosureSection::ProxySources,
            );
            app.expand_settings_disclosure(super::settings::SettingsDisclosureSection::RuleSources);
            cx.notify();
        });
        window.draw(cx).clear(cx);
        app.read_with(cx, |app, _| {
            assert_eq!(app.configuration_section, ConfigurationSection::General);
            assert_eq!(
                app.scrolls.configuration.children_count(),
                ConfigurationSection::ALL.len()
            );
            assert_eq!(app.scrolls.configuration.offset().y, px(0.0));
        });

        app.update(cx, |app, cx| {
            app.scroll_to_configuration_section(ConfigurationSection::Tailscale, cx);
        });
        window.draw(cx).clear(cx);
        app.read_with(cx, |app, _| {
            assert_eq!(app.configuration_section, ConfigurationSection::Tailscale);
        });

        app.update(cx, |app, cx| {
            app.scroll_to_configuration_section(ConfigurationSection::Runtime, cx);
        });
        window.draw(cx).clear(cx);
        app.read_with(cx, |app, _| {
            let scroll = &app.scrolls.configuration;
            let runtime = scroll.bounds_for_item(1).expect("runtime anchor");
            let target_scroll = (runtime.top() - scroll.bounds().top()).min(scroll.max_offset().y);
            assert!(
                target_scroll > px(0.0),
                "expected configuration document to scroll toward Runtime (max_offset {:?})",
                scroll.max_offset().y,
            );
            assert!(
                (scroll.offset().y + target_scroll).abs() <= px(1.0),
                "scroll offset {:?} did not reach expected target -{:?} (max_offset {:?})",
                scroll.offset().y,
                target_scroll,
                scroll.max_offset().y,
            );
        });

        app.update(cx, |app, cx| {
            app.scrolls
                .configuration
                .set_offset(point(px(0.0), -app.scrolls.configuration.max_offset().y));
            app.sync_configuration_directory(cx);
            assert_eq!(app.configuration_section, ConfigurationSection::Updates);
            app.scroll_to_configuration_section(ConfigurationSection::General, cx);
        });
        window.draw(cx).clear(cx);
        app.read_with(cx, |app, _| {
            assert_eq!(app.scrolls.configuration.offset().y, px(0.0));
            assert_eq!(
                app.scrolls.configuration.children_count(),
                ConfigurationSection::ALL.len()
            );
        });
    });

    let position = window_cx
        .update(|_, cx| app.read_with(cx, |app, _| app.scrolls.configuration.bounds().center()));
    for (delta, expected) in [
        (-10_000.0, ConfigurationSection::Updates),
        (10_000.0, ConfigurationSection::General),
    ] {
        window_cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.0), px(delta))),
            ..Default::default()
        });
        window_cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            app.read_with(cx, |app, _| assert_eq!(app.configuration_section, expected));
        });
    }
}

#[gpui::test]
fn configuration_wheel_at_bottom_does_not_jitter_or_jump_to_general(cx: &mut gpui::TestAppContext) {
    use super::ManisApp;
    use gpui::{AppContext as _, Modifiers, ScrollDelta, ScrollEvent, point, px};
    use manis_core::PrimaryWorkspace;

    cx.update(crate::init);
    let mut app = None;
    let (_, window_cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            let mut app = ManisApp::with_fixture_controller("http://127.0.0.1:9090");
            app.primary_workspace = PrimaryWorkspace::Configuration;
            app
        });
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");
    window_cx.update(|window, cx| window.draw(cx).clear(cx));

    // Scroll to the bottom of the collapsed Settings document (General's bottom card is still
    // near the top of the viewport, so any upward jitter off `-max_offset` would flip the
    // directory highlight back to General).
    let (position, max_y) = window_cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            let max_y = app.scrolls.configuration.max_offset().y;
            assert!(max_y > px(0.0), "collapsed settings page should overflow");
            app.scrolls.configuration.set_offset(point(px(0.0), -max_y));
            app.sync_configuration_directory(cx);
            assert_eq!(app.configuration_section, ConfigurationSection::Updates);
        });
        window.draw(cx).clear(cx);
        app.read_with(cx, |app, _| {
            (
                app.scrolls.configuration.bounds().center(),
                app.scrolls.configuration.max_offset().y,
            )
        })
    });
    window_cx.simulate_mouse_move(position, None, Modifiers::none());

    // Repeatedly scrolling further down with both discrete wheel lines and smooth pixel
    // deltas must keep the scroll offset clamped at `-max_y` and keep Updates selected.
    for _ in 0..5 {
        window_cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Lines(point(0.0, -3.0)),
            ..Default::default()
        });
        window_cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            app.read_with(cx, |app, _| {
                assert_eq!(app.scrolls.configuration.offset().y, -max_y);
                assert_eq!(app.configuration_section, ConfigurationSection::Updates);
            });
        });
    }
    for _ in 0..5 {
        window_cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.0), px(-30.0))),
            ..Default::default()
        });
        window_cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            app.read_with(cx, |app, _| {
                assert_eq!(app.scrolls.configuration.offset().y, -max_y);
                assert_eq!(app.configuration_section, ConfigurationSection::Updates);
            });
        });
    }
}

#[test]
fn app_update_checks_only_announce_new_versions_and_keep_known_releases() {
    use crate::app::{AppUpdateState, ManisApp};
    use crate::app_update::{AppUpdateError, AvailableUpdate};
    let mut app = ManisApp::with_fixture_controller("http://127.0.0.1:9090");
    let available = AvailableUpdate {
        version: "0.2.0".to_owned(),
    };
    app.finish_app_update_check(Ok(Some(available.clone())), AppUpdateState::Idle);
    assert_eq!(
        app.updates.app,
        AppUpdateState::Available(available.clone())
    );
    assert!(app.status.contains("0.2.0"));
    app.status = "unrelated status".to_owned();
    app.finish_app_update_check(Ok(Some(available.clone())), app.updates.app.clone());
    assert_eq!(app.status, "unrelated status");
    app.finish_app_update_check(
        Err(AppUpdateError::NetworkUnavailable),
        app.updates.app.clone(),
    );
    assert_eq!(app.updates.app, AppUpdateState::Available(available));
    app.updates.app = AppUpdateState::Checking;
    assert!(
        !app.configuration_mutation_busy(),
        "read-only checks must not block configuration editing"
    );
    app.finish_app_update_check(Ok(None), AppUpdateState::Checking);
    assert_eq!(app.updates.app, AppUpdateState::Current);
}

#[gpui::test]
fn app_update_link_stays_available_without_shifting_the_panel(cx: &mut gpui::TestAppContext) {
    use crate::app::{AppUpdateState, ManisApp};
    use crate::app_update::{self, AppUpdateError, AvailableUpdate};
    use gpui::{AppContext as _, Modifiers};
    use manis_core::PrimaryWorkspace;
    cx.update(crate::init);
    let mut app = None;
    let (_, window_cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| ManisApp::with_fixture_controller("http://127.0.0.1:9090"));
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");
    let mut expected_height = None;
    for state in [
        AppUpdateState::Idle,
        AppUpdateState::Checking,
        AppUpdateState::Current,
        AppUpdateState::Available(AvailableUpdate {
            version: "0.2.0".to_owned(),
        }),
        AppUpdateState::Failed(AppUpdateError::NetworkUnavailable),
    ] {
        window_cx.update(|window, cx| {
            app.update(cx, |app, cx| {
                app.primary_workspace = PrimaryWorkspace::Configuration;
                app.updates.app = state.clone();
                app.scroll_to_configuration_section(ConfigurationSection::Updates, cx);
            });
            window.draw(cx).clear(cx);
        });
        let panel = window_cx
            .debug_bounds("app-update-panel")
            .expect("update panel renders");
        assert_eq!(
            *expected_height.get_or_insert(panel.size.height),
            panel.size.height
        );
        assert!(
            window_cx.debug_bounds("app-update-check").is_some(),
            "inline refresh button renders next to version"
        );
        let button = window_cx
            .debug_bounds("app-update-github")
            .expect("GitHub action renders");
        window_cx.update(|_, cx| cx.open_url("https://example.invalid/reset"));
        window_cx.simulate_click(button.center(), Modifiers::none());
        assert_eq!(
            window_cx.opened_url().as_deref(),
            Some(app_update::REPOSITORY_URL)
        );
        window_cx.update(|_, cx| {
            app.read_with(cx, |app, _| assert_eq!(app.updates.app, state));
        });
    }
}

#[gpui::test]
fn source_settings_start_collapsed_and_toggle_on_click_or_navigation(
    cx: &mut gpui::TestAppContext,
) {
    use crate::app::ManisApp;
    use gpui::{AppContext as _, Modifiers};
    use manis_core::PrimaryWorkspace;

    cx.update(crate::init);
    let mut app = None;
    let (_, window_cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            let mut app = ManisApp::with_fixture_controller("http://127.0.0.1:9090");
            app.primary_workspace = PrimaryWorkspace::Configuration;
            app
        });
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");

    // Both proxy sources and rule sources start collapsed by default.
    window_cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        window_cx
            .debug_bounds("configuration-source-body")
            .is_none()
    );
    assert!(
        window_cx
            .debug_bounds("configuration-rule-sources-body")
            .is_none()
    );

    // Scrolling down keeps both collapsed; clicking ProxySources expands it in place.
    window_cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            let max_y = app.scrolls.configuration.max_offset().y;
            app.scrolls
                .configuration
                .set_offset(gpui::point(gpui::px(0.0), -max_y));
            cx.notify();
        });
        window.draw(cx).clear(cx);
    });
    assert!(
        window_cx
            .debug_bounds("configuration-source-body")
            .is_none()
    );
    let proxy_toggle = window_cx
        .debug_bounds("settings-disclosure-proxy-sources")
        .expect("collapsed proxy sources disclosure row renders");
    window_cx.simulate_click(proxy_toggle.center(), Modifiers::none());
    window_cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        window_cx
            .debug_bounds("configuration-source-body")
            .is_some()
    );

    // Clicking "+ Add source" inside the expanded header opens the editor without collapsing.
    if let Some(add_button) = window_cx.debug_bounds("configuration-add-proxy-source") {
        window_cx.simulate_click(add_button.center(), Modifiers::none());
        window_cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert!(gpui_component::WindowExt::has_active_dialog(window, cx));
            gpui_component::WindowExt::close_dialog(window, cx);
            window.draw(cx).clear(cx);
        });
        assert!(
            window_cx
                .debug_bounds("configuration-source-body")
                .is_some()
        );
    }

    // Second header click collapses ProxySources again.
    let proxy_toggle = window_cx
        .debug_bounds("settings-disclosure-proxy-sources")
        .expect("expanded proxy sources disclosure row stays visible");
    window_cx.simulate_click(proxy_toggle.center(), Modifiers::none());
    window_cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        window_cx
            .debug_bounds("configuration-source-body")
            .is_none()
    );

    // Sidebar jump to RuleSources expands it; clicking its header collapses it back.
    window_cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.scroll_to_configuration_section(ConfigurationSection::RuleSources, cx);
        });
        window.draw(cx).clear(cx);
    });
    assert!(
        window_cx
            .debug_bounds("configuration-rule-sources-body")
            .is_some()
    );
    let rule_toggle = window_cx
        .debug_bounds("settings-disclosure-rule-sources")
        .expect("rule sources disclosure header renders");
    window_cx.simulate_click(rule_toggle.center(), Modifiers::none());
    window_cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        window_cx
            .debug_bounds("configuration-rule-sources-body")
            .is_none()
    );
}

#[gpui::test]
fn tailscale_settings_start_collapsed_and_toggle_on_click_or_navigation(
    cx: &mut gpui::TestAppContext,
) {
    use crate::app::ManisApp;
    use gpui::{AppContext as _, Modifiers};
    use manis_core::PrimaryWorkspace;

    cx.update(crate::init);
    let mut app = None;
    let (_, window_cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            let mut app = ManisApp::with_fixture_controller("http://127.0.0.1:9090");
            app.primary_workspace = PrimaryWorkspace::Configuration;
            app
        });
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");

    // Tailscale starts collapsed by default.
    window_cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        window_cx
            .debug_bounds("configuration-tailscale-body")
            .is_none()
    );

    // Sidebar jump to Tailscale expands it; clicking its header collapses and re-expands it.
    window_cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.scroll_to_configuration_section(ConfigurationSection::Tailscale, cx);
        });
        window.draw(cx).clear(cx);
    });
    assert!(
        window_cx
            .debug_bounds("configuration-tailscale-body")
            .is_some()
    );
    let tailscale_toggle = window_cx
        .debug_bounds("settings-disclosure-tailscale")
        .expect("tailscale disclosure header renders");
    window_cx.simulate_click(tailscale_toggle.center(), Modifiers::none());
    window_cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        window_cx
            .debug_bounds("configuration-tailscale-body")
            .is_none()
    );
    let tailscale_toggle = window_cx
        .debug_bounds("settings-disclosure-tailscale")
        .expect("collapsed tailscale disclosure header stays visible");
    window_cx.simulate_click(tailscale_toggle.center(), Modifiers::none());
    window_cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        window_cx
            .debug_bounds("configuration-tailscale-body")
            .is_some()
    );
}

#[gpui::test]
fn header_update_controls_track_available_downloading_ready_and_dismiss(
    cx: &mut gpui::TestAppContext,
) {
    use crate::app::{AppUpdateState, ManisApp};
    use crate::app_update::{AvailableUpdate, DownloadProgress};
    use gpui::{AppContext as _, Modifiers};
    cx.update(crate::init);
    let mut app = None;
    let (_, window_cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| ManisApp::with_fixture_controller("http://127.0.0.1:9090"));
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");
    let update = AvailableUpdate {
        version: "0.2.0".to_owned(),
    };

    // Idle: no update check icon or pill appears in the top command bar.
    window_cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(window_cx.debug_bounds("header-update-check").is_none());
    assert!(window_cx.debug_bounds("header-update-action").is_none());
    assert!(window_cx.debug_bounds("header-update-progress").is_none());

    // Available: shows the primary update pill with dismiss badge; dismissing hides only the pill.
    window_cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.updates.app = AppUpdateState::Available(update.clone());
            cx.notify();
        });
        window.draw(cx).clear(cx);
    });
    assert!(window_cx.debug_bounds("header-update-action").is_some());
    let dismiss = window_cx
        .debug_bounds("header-update-dismiss")
        .expect("dismiss badge renders on available pill");
    window_cx.simulate_click(dismiss.center(), Modifiers::none());
    window_cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(window_cx.debug_bounds("header-update-action").is_none());
    window_cx.update(|_, cx| {
        app.read_with(cx, |app, _| {
            assert_eq!(app.updates.app, AppUpdateState::Available(update.clone()));
        });
    });

    // Downloading: shows the soft progress pill with live percent + speed and no dismiss badge.
    window_cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.updates.app = AppUpdateState::Downloading {
                update: update.clone(),
                progress: DownloadProgress {
                    downloaded_bytes: 800_000,
                    total_bytes: Some(10_000_000),
                    bytes_per_second: 2_306_867,
                },
            };
            cx.notify();
        });
        window.draw(cx).clear(cx);
    });
    assert!(window_cx.debug_bounds("header-update-progress").is_some());
    assert!(window_cx.debug_bounds("header-update-dismiss").is_none());

    // Ready: clears dismissal and shows the install pill again.
    window_cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.updates.dismissed_app_version = None;
            app.updates.app = AppUpdateState::Ready {
                update: update.clone(),
                package: std::path::PathBuf::from("/tmp/Manis-0.2.0.zip"),
            };
            cx.notify();
        });
        window.draw(cx).clear(cx);
    });
    assert!(window_cx.debug_bounds("header-update-action").is_some());
    assert!(window_cx.debug_bounds("header-update-dismiss").is_some());
    assert!(window_cx.debug_bounds("header-update-progress").is_none());
}

#[test]
fn download_progress_pill_formats_percent_and_speed() {
    use crate::app_update::DownloadProgress;
    use crate::localization::{Language, copy};

    let progress = DownloadProgress {
        downloaded_bytes: 800_000,
        total_bytes: Some(10_000_000),
        bytes_per_second: 2_306_867,
    };
    assert_eq!(
        copy::app_update::downloading_progress_pill(Language::SimplifiedChinese, progress),
        "正在下载... 8% · 2.2 MB/s"
    );
    assert_eq!(
        copy::app_update::downloading_progress_pill(Language::English, progress),
        "Downloading... 8% · 2.2 MB/s"
    );

    let unknown_total = DownloadProgress {
        downloaded_bytes: 1_572_864,
        total_bytes: None,
        bytes_per_second: 512 * 1024,
    };
    assert_eq!(
        copy::app_update::downloading_progress_pill(Language::SimplifiedChinese, unknown_total,),
        "正在下载... 1.5 MB · 512 KB/s"
    );
}

#[test]
fn remote_rule_sources_start_open_and_remember_collapse() {
    let mut workspace = NodeWorkspaceState::default();
    let key = rule_source_expansion_key("qx-rule-deadbeef");

    assert!(!workspace.is_group_collapsed(&key));
    assert!(rule_group_is_open(&workspace, &key));
    workspace.toggle_group(&key);
    assert!(workspace.is_group_collapsed(&key));
    assert!(!rule_group_is_open(&workspace, &key));
    assert_eq!(key, "routing-rule-source:qx-rule-deadbeef");
}

#[test]
fn manual_rules_use_the_same_collapsible_group_state() {
    let mut workspace = NodeWorkspaceState::default();

    assert!(!workspace.is_group_collapsed(MANUAL_RULES_EXPANSION_KEY));
    assert!(rule_group_is_open(&workspace, MANUAL_RULES_EXPANSION_KEY));
    workspace.toggle_group(MANUAL_RULES_EXPANSION_KEY);
    assert!(workspace.is_group_collapsed(MANUAL_RULES_EXPANSION_KEY));
    assert!(!rule_group_is_open(&workspace, MANUAL_RULES_EXPANSION_KEY));
}

#[test]
fn manual_rule_rows_expose_keyboard_edit_toggle_and_delete_actions() {
    assert_eq!(
        manual_rule_keyboard_action_for("enter", false, false),
        Some(ManualRuleKeyboardAction::Edit)
    );
    assert_eq!(
        manual_rule_keyboard_action_for("space", false, false),
        Some(ManualRuleKeyboardAction::Toggle)
    );
    assert_eq!(
        manual_rule_keyboard_action_for("delete", false, false),
        Some(ManualRuleKeyboardAction::Delete)
    );
    assert_eq!(manual_rule_keyboard_action_for("enter", true, false), None);
    assert_eq!(manual_rule_keyboard_action_for("delete", false, true), None);
}

#[test]
fn source_update_time_is_compact_and_handles_clock_rollback() {
    assert_eq!(
        source_update_label(0, 10_000, Language::SimplifiedChinese),
        "从未更新"
    );
    assert_eq!(
        source_update_label(9_980, 10_000, Language::SimplifiedChinese),
        "刚刚更新"
    );
    assert_eq!(
        source_update_label(6_400, 10_000, Language::SimplifiedChinese),
        "1 小时前更新"
    );
    assert_eq!(
        source_update_label(10_100, 10_000, Language::SimplifiedChinese),
        "刚刚更新"
    );
    assert_eq!(
        source_update_label(6_400, 10_000, Language::English),
        "Updated 1 hr ago"
    );
}
