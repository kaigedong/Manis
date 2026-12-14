use crate::diagnostics::UiLogEntry;
use crate::mihomo::KernelLogEntry;

use super::{
    LogRowRef, ManisApp,
    filter::{
        LogClearWatermarks, LogFilterQuery, LogLevel, LogLevelFilter, LogSourceFilter,
        display_log_text, format_local_time, kernel_log_matches, merge_and_filter_live_logs,
        ui_log_matches,
    },
    rows::LOG_ROW_HEIGHT,
    toolbar::{logs_copied, logs_summary},
};

#[test]
fn log_time_is_shown_in_the_local_offset() {
    // 01:02:03 UTC on each viewer's own wall clock.
    assert_eq!(format_local_time(3_723_000, 8 * 3_600), "09:02:03");
    assert_eq!(format_local_time(3_723_000, 0), "01:02:03");
    // Half-hour zones such as India must not be rounded away.
    assert_eq!(format_local_time(3_723_000, 5 * 3_600 + 1_800), "06:32:03");
}

#[test]
fn a_local_offset_may_move_the_clock_across_midnight() {
    // 02:00:00 UTC is the previous evening in New York.
    assert_eq!(format_local_time(7_200_000, -5 * 3_600), "21:00:00");
    // 23:00:00 UTC is the next morning in Shanghai.
    assert_eq!(format_local_time(82_800_000, 8 * 3_600), "07:00:00");
}

#[test]
fn severity_drives_the_level_colour() {
    let theme = crate::theme::Theme::light();

    assert_eq!(
        LogLevel::classify("ERROR").fill(theme).0,
        theme.status_error
    );
    assert_eq!(
        LogLevel::classify("WARN").fill(theme).0,
        theme.status_warning
    );
    assert_eq!(LogLevel::classify("INFO").fill(theme).0, theme.log_info);
    assert_eq!(LogLevel::classify("DEBUG").fill(theme).0, theme.log_debug);
    assert_eq!(LogLevel::classify("TRACE").fill(theme).0, theme.log_trace);
}

#[test]
fn kernel_level_spellings_map_to_the_same_colours() {
    let theme = crate::theme::Theme::dark();

    // Mihomo writes "warning" and lowercases everything.
    assert_eq!(
        LogLevel::classify("warning").fill(theme).0,
        theme.status_warning
    );
    assert_eq!(
        LogLevel::classify("warn").fill(theme).0,
        theme.status_warning
    );
    assert_eq!(
        LogLevel::classify("error").fill(theme).0,
        theme.status_error
    );
    assert_eq!(
        LogLevel::classify("fatal").fill(theme).0,
        theme.status_error
    );
    assert_eq!(
        LogLevel::classify("panic").fill(theme).0,
        theme.status_error
    );
    assert_eq!(LogLevel::classify("info").fill(theme).0, theme.log_info);
    assert_eq!(LogLevel::classify("debug").fill(theme).0, theme.log_debug);
    assert_eq!(LogLevel::classify("trace").fill(theme).0, theme.log_trace);
    // An unknown level must stay legible rather than borrow a severity colour.
    assert_eq!(
        LogLevel::classify("silly").fill(theme).0,
        theme.text_secondary
    );
}

#[test]
fn log_levels_are_visually_distinct_in_both_themes() {
    for theme in [crate::theme::Theme::light(), crate::theme::Theme::dark()] {
        let colors = [
            theme.log_trace,
            theme.log_debug,
            theme.log_info,
            theme.status_warning,
            theme.status_error,
        ];
        for (index, color) in colors.iter().enumerate() {
            for other in &colors[index + 1..] {
                assert_ne!(color, other);
            }
            assert_ne!(*color, theme.action_primary);
            assert_ne!(*color, theme.text_tertiary);
        }
    }
}

#[test]
fn log_summary_uses_selected_language() {
    assert_eq!(
        logs_summary(crate::localization::Language::English),
        "Sensitive data hidden"
    );
    assert_eq!(
        logs_summary(crate::localization::Language::SimplifiedChinese),
        "敏感信息已隐藏"
    );
}

#[test]
fn log_filter_matches_event_detail_level_and_operation_number() {
    let entry = UiLogEntry {
        sequence: 12,
        timestamp_ms: 0,
        level: "ERROR".to_owned(),
        operation_id: Some(5),
        event: "proxy.mode.failed".to_owned(),
        detail: Some("helper timed out".to_owned()),
    };

    for query in ["proxy", "ERROR", "timed out", "op-0005", "12", ""] {
        assert!(ui_log_matches(
            &entry,
            &query.to_lowercase(),
            LogLevelFilter::All,
            crate::localization::Language::English,
        ));
    }
    assert!(!ui_log_matches(
        &entry,
        "routing",
        LogLevelFilter::All,
        crate::localization::Language::English,
    ));
}

/// The level filter narrows by severity, and DEBUG keeps the finer TRACE lines visible.
#[test]
fn the_level_filter_narrows_by_severity() {
    let entries = [
        ("ERROR", LogLevelFilter::Error),
        ("warning", LogLevelFilter::Warn),
        ("info", LogLevelFilter::Info),
        ("debug", LogLevelFilter::Debug),
        ("trace", LogLevelFilter::Debug),
    ];
    for (level, filter) in entries {
        for candidate in LogLevelFilter::ALL {
            let kept = ui_log_matches(
                &UiLogEntry {
                    sequence: 1,
                    timestamp_ms: 0,
                    level: level.to_owned(),
                    operation_id: None,
                    event: "kernel.started".to_owned(),
                    detail: None,
                },
                "",
                candidate,
                crate::localization::Language::English,
            );
            let expected = candidate == LogLevelFilter::All || candidate == filter;
            assert_eq!(kept, expected, "{level} under {candidate:?}");
        }
    }
}

/// Copying puts exactly the entries the filter leaves visible on the clipboard.
#[gpui::test]
fn copying_logs_writes_the_visible_entries_to_the_clipboard(cx: &mut gpui::TestAppContext) {
    use gpui::{AppContext as _, ClipboardItem};

    cx.update(crate::init);
    let mut app = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| ManisApp::with_fixture_controller("http://127.0.0.1:1"));
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.write_to_clipboard(ClipboardItem::new_string(String::new()));

    crate::diagnostics::record_event(
        crate::diagnostics::LogLevel::Info,
        "logs.copy.fixture",
        "visible detail",
    );
    cx.update(|window, cx| {
        app.update(cx, |app, _| {
            app.telemetry.logs_state.level_filter = LogLevelFilter::Info;
        });
        window.draw(cx).clear(cx);
        app.update(cx, ManisApp::copy_logs_to_clipboard);
    });

    let copied = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("clipboard text");
    assert!(copied.contains("logs.copy.fixture"), "{copied}");
    assert!(!copied.contains("workspace."), "{copied}");
    app.read_with(cx, |app, _| {
        // The notice follows the interface language, which the fixture resolves from the
        // host locale, so assert the pair rather than one fixed translation.
        assert_eq!(app.status, logs_copied(app.language()));
    });
}

#[test]
fn the_level_filter_labels_match_the_design_copy() {
    for (filter, chinese, english) in [
        (LogLevelFilter::All, "全部", "All"),
        (LogLevelFilter::Error, "ERROR", "ERROR"),
        (LogLevelFilter::Warn, "WARN", "WARN"),
        (LogLevelFilter::Info, "INFO", "INFO"),
        (LogLevelFilter::Debug, "DEBUG", "DEBUG"),
    ] {
        assert_eq!(
            filter.label(crate::localization::Language::SimplifiedChinese),
            chinese
        );
        assert_eq!(
            filter.label(crate::localization::Language::English),
            english
        );
    }
}

#[test]
fn the_level_tag_shows_one_canonical_label_per_severity() {
    assert_eq!(LogLevel::classify("warning").name(), "WARN");
    assert_eq!(LogLevel::classify("fatal").name(), "ERROR");
    assert_eq!(LogLevel::classify("silly").name(), "");
}

#[test]
fn internal_group_names_are_humanized_in_display_and_search() {
    let probe = "[TCP] 127.0.0.1:60626 --> api.ipify.org:443 using __MANIS_EXIT_IP_PROBE__[AU 01]";
    assert_eq!(
        display_log_text(probe, crate::localization::Language::SimplifiedChinese),
        "[TCP] 127.0.0.1:60626 --> api.ipify.org:443 using 出口探测[AU 01]"
    );
    assert_eq!(
        display_log_text(probe, crate::localization::Language::English),
        "[TCP] 127.0.0.1:60626 --> api.ipify.org:443 using Exit IP probe[AU 01]"
    );

    let global = "match Match using __MANIS_GLOBAL__[HK 01]";
    assert_eq!(
        display_log_text(global, crate::localization::Language::SimplifiedChinese),
        "match Match using 全局[HK 01]"
    );
    assert_eq!(
        display_log_text(global, crate::localization::Language::English),
        "match Match using Global[HK 01]"
    );

    let entry = KernelLogEntry {
        sequence: 7,
        level: "info".to_owned(),
        payload: probe.to_owned(),
        timestamp_ms: 0,
    };
    assert!(kernel_log_matches(
        &entry,
        "出口探测",
        LogLevelFilter::All,
        crate::localization::Language::SimplifiedChinese,
    ));
    assert!(!kernel_log_matches(
        &entry,
        "__manis_exit_ip_probe__",
        LogLevelFilter::All,
        crate::localization::Language::SimplifiedChinese,
    ));
    assert!(kernel_log_matches(
        &entry,
        "exit ip probe",
        LogLevelFilter::All,
        crate::localization::Language::English,
    ));
}

#[test]
fn live_merge_interleaves_kernel_and_app_logs_chronologically_and_counts_severities() {
    let kernel = [
        KernelLogEntry {
            sequence: 1,
            level: "info".to_owned(),
            payload: "older kernel".to_owned(),
            timestamp_ms: 1_000,
        },
        KernelLogEntry {
            sequence: 2,
            level: "error".to_owned(),
            payload: "newest kernel".to_owned(),
            timestamp_ms: 3_000,
        },
    ];
    let ui = [UiLogEntry {
        sequence: 5,
        timestamp_ms: 2_000,
        level: "WARN".to_owned(),
        operation_id: Some(9),
        event: "middle.ui.event".to_owned(),
        detail: None,
    }];

    let (rows, counts, has_any) = merge_and_filter_live_logs(
        kernel.iter(),
        &ui,
        LogClearWatermarks {
            kernel_seq: 0,
            ui_seq: 0,
        },
        LogFilterQuery {
            normalized_query: "",
            level_filter: LogLevelFilter::All,
            source_filter: LogSourceFilter::All,
            language: crate::localization::Language::English,
        },
    );
    assert!(has_any);
    assert_eq!(counts.errors, 1);
    assert_eq!(counts.warnings, 1);
    assert_eq!(
        rows,
        vec![
            LogRowRef::LiveKernel(1),
            LogRowRef::LiveUi(0),
            LogRowRef::LiveKernel(0),
        ]
    );

    let (app_only, app_counts, _) = merge_and_filter_live_logs(
        kernel.iter(),
        &ui,
        LogClearWatermarks {
            kernel_seq: 0,
            ui_seq: 0,
        },
        LogFilterQuery {
            normalized_query: "",
            level_filter: LogLevelFilter::All,
            source_filter: LogSourceFilter::App,
            language: crate::localization::Language::English,
        },
    );
    assert_eq!(app_only, vec![LogRowRef::LiveUi(0)]);
    assert_eq!(app_counts.errors, 0);
    assert_eq!(app_counts.warnings, 1);
}

#[test]
fn clear_watermarks_hide_older_entries_without_blocking_newer_ones() {
    let kernel = [
        KernelLogEntry {
            sequence: 10,
            level: "info".to_owned(),
            payload: "cleared".to_owned(),
            timestamp_ms: 1_000,
        },
        KernelLogEntry {
            sequence: 11,
            level: "info".to_owned(),
            payload: "kept".to_owned(),
            timestamp_ms: 2_000,
        },
    ];
    let ui = [
        UiLogEntry {
            sequence: 4,
            timestamp_ms: 1_500,
            level: "ERROR".to_owned(),
            operation_id: None,
            event: "cleared.ui".to_owned(),
            detail: None,
        },
        UiLogEntry {
            sequence: 5,
            timestamp_ms: 2_500,
            level: "INFO".to_owned(),
            operation_id: None,
            event: "kept.ui".to_owned(),
            detail: None,
        },
    ];

    let (rows, counts, has_any) = merge_and_filter_live_logs(
        kernel.iter(),
        &ui,
        LogClearWatermarks {
            kernel_seq: 10,
            ui_seq: 4,
        },
        LogFilterQuery {
            normalized_query: "",
            level_filter: LogLevelFilter::All,
            source_filter: LogSourceFilter::All,
            language: crate::localization::Language::English,
        },
    );
    assert!(has_any);
    assert_eq!(counts.errors, 0);
    assert_eq!(rows, vec![LogRowRef::LiveUi(1), LogRowRef::LiveKernel(1)]);
}

#[gpui::test]
fn logs_scroll_anchors_viewport_when_new_entries_arrive_while_scrolled_down(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{AppContext as _, point, px};
    use manis_core::PrimaryWorkspace;

    cx.update(crate::init);
    let mut app = None;
    let (_, window_cx) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|_| {
            let mut app = crate::app::ManisApp::with_fixture_controller("http://127.0.0.1:9090");
            app.primary_workspace = PrimaryWorkspace::Logs;
            app.telemetry.logs_state.source_filter = LogSourceFilter::Kernel;
            for seq in 1..=60_u64 {
                app.telemetry.kernel_logs.push_back(KernelLogEntry {
                    sequence: seq,
                    level: "info".to_owned(),
                    payload: format!("log entry {seq}"),
                    timestamp_ms: u128::from(seq) * 1_000,
                });
            }
            app
        });
        app = Some(entity.clone());
        crate::root(entity, window, cx)
    });
    let app = app.expect("fixture app");

    // Initial render at top: prepending new logs stays pinned at y == 0.
    window_cx.update(|window, cx| window.draw(cx).clear(cx));
    window_cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.telemetry.kernel_logs.push_back(KernelLogEntry {
                sequence: 61,
                level: "info".to_owned(),
                payload: "new top log 61".to_owned(),
                timestamp_ms: 61_000,
            });
            cx.notify();
        });
        window.draw(cx).clear(cx);
    });
    let offset_at_top = window_cx.update(|_, cx| {
        app.read_with(cx, |app, _| {
            app.telemetry
                .logs_state
                .scroll_handle
                .0
                .borrow()
                .base_handle
                .offset()
                .y
        })
    });
    assert_eq!(offset_at_top, px(0.0));

    // Scroll down 200px into older logs, then prepend 3 newer entries.
    window_cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            let base = app
                .telemetry
                .logs_state
                .scroll_handle
                .0
                .borrow()
                .base_handle
                .clone();
            base.set_offset(point(px(0.0), px(-200.0)));
            cx.notify();
        });
        window.draw(cx).clear(cx);
    });
    window_cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            for seq in 62..=64_u64 {
                app.telemetry.kernel_logs.push_back(KernelLogEntry {
                    sequence: seq,
                    level: "info".to_owned(),
                    payload: format!("new log {seq}"),
                    timestamp_ms: u128::from(seq) * 1_000,
                });
            }
            cx.notify();
        });
        window.draw(cx).clear(cx);
    });
    let anchored_y = window_cx.update(|_, cx| {
        app.read_with(cx, |app, _| {
            app.telemetry
                .logs_state
                .scroll_handle
                .0
                .borrow()
                .base_handle
                .offset()
                .y
        })
    });
    assert!(
        (f32::from(anchored_y) - (-200.0 - 3.0 * LOG_ROW_HEIGHT)).abs() < 1.0,
        "expected scroll offset to shift by 3 rows (-314px), got {anchored_y:?}"
    );
}
