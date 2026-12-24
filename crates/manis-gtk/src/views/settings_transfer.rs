//! Portable `config.jsonc` file import, file export, clipboard-enabled editor, and automatic
//! backup directory helpers rendered inside the collapsible Configuration disclosure card.

use std::cell::RefCell;
use std::os::unix::fs::PermissionsExt;
use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use manis_service::control_api::protocol::ValidateConfigData;
use manis_service::control_api::{ControlRequest, ValidateConfigParams};
use manis_service::service::{PortableConfigExportData, ServiceCommand};

use crate::model::tr;
use crate::runtime::LinuxRuntime;

const MAX_IMPORT_BYTES: u64 = 4 * 1024 * 1024;

/// Builds the in-place body for the collapsible `配置导入、导出与备份` disclosure card.
pub fn build_transfer_disclosure_body(
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let body = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    body.add_css_class("manis-disclosure-body");

    body.append(&build_export_row(zh, runtime, toast_overlay));
    body.append(&build_import_row(
        zh,
        runtime,
        toast_overlay,
        on_state_changed,
    ));
    body.append(&build_editor_row(
        zh,
        runtime,
        toast_overlay,
        on_state_changed,
    ));
    body.append(&build_backup_row(zh, runtime, toast_overlay));
    body
}

fn make_transfer_action_row(
    title: &str,
    subtitle: &str,
    button: &gtk4::Button,
    has_top_divider: bool,
) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    row.set_margin_bottom(6);
    if has_top_divider {
        row.add_css_class("manis-policy-row-divider");
        row.set_margin_top(6);
    }

    let text_col = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    text_col.set_hexpand(true);
    text_col.set_valign(gtk4::Align::Center);
    let title_lbl = gtk4::Label::new(Some(title));
    title_lbl.set_halign(gtk4::Align::Start);
    title_lbl.add_css_class("manis-row-title");
    let sub_lbl = gtk4::Label::new(Some(subtitle));
    sub_lbl.set_halign(gtk4::Align::Start);
    sub_lbl.add_css_class("manis-caption");
    text_col.append(&title_lbl);
    text_col.append(&sub_lbl);

    button.set_valign(gtk4::Align::Center);
    row.append(&text_col);
    row.append(button);
    row
}

fn build_export_row(
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
) -> gtk4::Box {
    let btn = gtk4::Button::with_label(tr(zh, "导出配置…", "Export…"));
    btn.add_css_class("manis-secondary-btn");
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        btn.connect_clicked(move |b| {
            trigger_export_dialog(b, zh, &rt, &toast);
        });
    }
    make_transfer_action_row(
        tr(zh, "导出配置文件", "Export Config File"),
        tr(
            zh,
            "保存为跨平台便携 manis-config.jsonc（不含本机密钥）",
            "Save portable manis-config.jsonc (excludes device secrets)",
        ),
        &btn,
        false,
    )
}

fn trigger_export_dialog(
    anchor: &gtk4::Button,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
) {
    let resp = runtime
        .borrow()
        .dispatch(ServiceCommand::ExportPortableConfig);
    if !resp.ok {
        if let Some(err) = resp.error {
            toast_overlay.add_toast(crate::views::make_toast(&err.message));
        }
        return;
    }
    let Some(export) = resp
        .data
        .and_then(|v| serde_json::from_value::<PortableConfigExportData>(v).ok())
    else {
        toast_overlay.add_toast(crate::views::make_toast(tr(
            zh,
            "无法读取便携配置内容",
            "Failed to serialize portable config",
        )));
        return;
    };

    let dialog = gtk4::FileDialog::builder()
        .title(tr(zh, "导出 Manis 配置文件", "Export Manis Configuration"))
        .initial_name("manis-config.jsonc")
        .build();
    let parent_win = anchor.root().and_downcast::<gtk4::Window>();
    let toast = toast_overlay.clone();
    dialog.save(
        parent_win.as_ref(),
        gtk4::gio::Cancellable::NONE,
        move |res| match res {
            Ok(file) => {
                if let Some(path) = file.path() {
                    match write_exported_file(&path, export.content.as_bytes()) {
                        Ok(()) => {
                            let name = path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("manis-config.jsonc");
                            toast.add_toast(crate::views::make_toast(&if zh {
                                format!("已导出便携配置至 {name}")
                            } else {
                                format!("Exported portable config to {name}")
                            }));
                        }
                        Err(err) => toast.add_toast(crate::views::make_toast(&err)),
                    }
                }
            }
            Err(err) => {
                if !err.matches(gtk4::DialogError::Dismissed) {
                    toast.add_toast(crate::views::make_toast(&err.to_string()));
                }
            }
        },
    );
}

fn write_exported_file(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| e.to_string())?;
    let perms = std::fs::Permissions::from_mode(0o600);
    std::fs::set_permissions(path, perms).map_err(|e| e.to_string())
}

fn build_import_row(
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let btn = gtk4::Button::with_label(tr(zh, "导入配置…", "Import…"));
    btn.add_css_class("manis-secondary-btn");
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        btn.connect_clicked(move |b| {
            trigger_import_dialog(b, zh, &rt, &toast, &cb);
        });
    }
    make_transfer_action_row(
        tr(zh, "导入配置文件", "Import Config File"),
        tr(
            zh,
            "先预演校验变更并在确认后自动备份当前配置",
            "Dry-run validates changes and backs up current config before applying",
        ),
        &btn,
        true,
    )
}

fn trigger_import_dialog(
    anchor: &gtk4::Button,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let dialog = gtk4::FileDialog::builder()
        .title(tr(
            zh,
            "选择要导入的 Manis 配置文件",
            "Choose Manis Config File",
        ))
        .build();
    let parent_win = anchor.root().and_downcast::<gtk4::Window>();
    let anchor_w = anchor.clone();
    let rt = Rc::clone(runtime);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    dialog.open(
        parent_win.as_ref(),
        gtk4::gio::Cancellable::NONE,
        move |res| match res {
            Ok(file) => {
                let Some(path) = file.path() else {
                    return;
                };
                match read_import_file(&path, zh) {
                    Ok(content) => {
                        validate_and_confirm_import(&anchor_w, zh, content, &rt, &toast, &cb);
                    }
                    Err(err) => toast.add_toast(crate::views::make_toast(&err)),
                }
            }
            Err(err) => {
                if !err.matches(gtk4::DialogError::Dismissed) {
                    toast.add_toast(crate::views::make_toast(&err.to_string()));
                }
            }
        },
    );
}

fn read_import_file(path: &std::path::Path, zh: bool) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_IMPORT_BYTES {
        return Err(tr(
            zh,
            "配置文件超过 4 MiB 上限，已拒绝读取",
            "Config file exceeds the 4 MiB safety limit",
        )
        .to_owned());
    }
    std::fs::read_to_string(path).map_err(|e| e.to_string())
}

fn validate_and_confirm_import(
    parent: &impl IsA<gtk4::Widget>,
    zh: bool,
    content: String,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let resp = runtime
        .borrow()
        .dispatch(ServiceCommand::Control(ControlRequest::ValidateConfig(
            ValidateConfigParams {
                content: content.clone(),
            },
        )));
    if !resp.ok {
        if let Some(err) = resp.error {
            toast_overlay.add_toast(crate::views::make_toast(&err.message));
        }
        return;
    }
    let Some(val) = resp
        .data
        .and_then(|v| serde_json::from_value::<ValidateConfigData>(v).ok())
    else {
        return;
    };
    if !val.valid {
        toast_overlay.add_toast(crate::views::make_toast(tr(
            zh,
            "配置格式校验未通过",
            "Config validation failed",
        )));
        return;
    }

    let body = if zh {
        format!(
            "校验通过（manis-config-v2）。即将导入：\n\n• 订阅来源：{} · 单节点：{}\n• 策略组：{} · 远程规则源：{}\n• 本地规则组：{} · 手动规则：{}\n\n应用前将自动备份当前配置。",
            val.subscriptions,
            val.single_nodes,
            val.policy_groups,
            val.rule_sources,
            val.local_rule_groups,
            val.manual_rules,
        )
    } else {
        format!(
            "Validation passed (manis-config-v2). Ready to import:\n\n• Subscriptions: {} · Single nodes: {}\n• Policy groups: {} · Remote rule sources: {}\n• Local rule groups: {} · Manual rules: {}\n\nYour current config will be automatically backed up first.",
            val.subscriptions,
            val.single_nodes,
            val.policy_groups,
            val.rule_sources,
            val.local_rule_groups,
            val.manual_rules,
        )
    };

    let alert = adw::AlertDialog::builder()
        .heading(tr(zh, "确认导入便携配置？", "Confirm Config Import?"))
        .body(&body)
        .build();
    alert.add_response("cancel", tr(zh, "取消", "Cancel"));
    alert.add_response("import", tr(zh, "备份并导入", "Backup & Import"));
    alert.set_response_appearance("import", adw::ResponseAppearance::Suggested);
    alert.set_default_response(Some("import"));
    alert.set_close_response("cancel");

    let rt = Rc::clone(runtime);
    let toast = toast_overlay.clone();
    let cb = Rc::clone(on_state_changed);
    alert.connect_response(None, move |_, response| {
        if response != "import" {
            return;
        }
        let apply = rt.borrow().dispatch(ServiceCommand::ImportPortableConfig {
            content: content.clone(),
        });
        if apply.ok {
            toast.add_toast(crate::views::make_toast(tr(
                zh,
                "已自动备份旧配置并导入新配置",
                "Old config backed up and new config imported",
            )));
            cb();
        } else if let Some(err) = apply.error {
            toast.add_toast(crate::views::make_toast(&err.message));
        }
    });
    alert.present(Some(parent));
}

fn build_editor_row(
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let btn = gtk4::Button::with_label(tr(zh, "打开编辑器…", "Open Editor…"));
    btn.add_css_class("manis-secondary-btn");
    {
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        btn.connect_clicked(move |b| {
            open_portable_config_dialog(b, zh, &rt, &toast, &cb);
        });
    }
    make_transfer_action_row(
        tr(zh, "编辑便携 config.jsonc", "Edit Portable config.jsonc"),
        tr(
            zh,
            "直接查看、复制、粘贴、预演校验或应用 JSONC 文本",
            "Inspect, copy, paste, dry-run validate, or apply raw JSONC text",
        ),
        &btn,
        true,
    )
}

fn build_backup_row(
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
) -> gtk4::Box {
    let backup_dir = manis_service::config_backup::backup_root(runtime.borrow().store_dir()).ok();
    let dir_exists = backup_dir.as_ref().is_some_and(|p| p.is_dir());
    let subtitle = if dir_exists {
        tr(
            zh,
            "导入或迁移前自动保留历史配置快照",
            "Automatic snapshots created before each import or migration",
        )
    } else {
        tr(
            zh,
            "首次导入或迁移后自动创建备份目录",
            "Backup folder is created automatically on first import",
        )
    };

    let open_btn = gtk4::Button::with_label(tr(zh, "打开目录", "Open Folder"));
    open_btn.add_css_class("manis-secondary-btn");
    open_btn.set_sensitive(dir_exists);
    if let Some(dir) = backup_dir {
        let toast = toast_overlay.clone();
        open_btn.connect_clicked(move |b| {
            let parent_win = b.root().and_downcast::<gtk4::Window>();
            let launcher = gtk4::FileLauncher::new(Some(&gtk4::gio::File::for_path(&dir)));
            let toast_c = toast.clone();
            launcher.launch(
                parent_win.as_ref(),
                gtk4::gio::Cancellable::NONE,
                move |res| {
                    if let Err(err) = res {
                        toast_c.add_toast(crate::views::make_toast(&err.to_string()));
                    }
                },
            );
        });
    }
    make_transfer_action_row(
        tr(zh, "自动备份目录", "Automatic Backups"),
        subtitle,
        &open_btn,
        true,
    )
}

/// Opens the raw `config.jsonc` editor dialog with copy, paste, dry-run validation, and apply.
pub fn open_portable_config_dialog(
    parent: &impl IsA<gtk4::Widget>,
    zh: bool,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let exported = runtime
        .borrow()
        .dispatch(ServiceCommand::ExportPortableConfig)
        .data
        .and_then(|v| serde_json::from_value::<PortableConfigExportData>(v).ok())
        .map_or_else(
            || "{\n  \"schemaVersion\": 2\n}\n".to_owned(),
            |d| d.content,
        );

    let dialog = adw::Dialog::builder()
        .title(tr(
            zh,
            "便携配置 config.jsonc (manis-config-v2)",
            "Portable config.jsonc (manis-config-v2)",
        ))
        .content_width(700)
        .content_height(560)
        .build();

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());

    let content = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(10)
        .margin_top(12)
        .margin_bottom(16)
        .margin_start(16)
        .margin_end(16)
        .build();

    let buffer = gtk4::TextBuffer::new(None);
    buffer.set_text(&exported);
    let text_view = gtk4::TextView::builder()
        .buffer(&buffer)
        .monospace(true)
        .build();
    content.append(
        &gtk4::ScrolledWindow::builder()
            .vexpand(true)
            .child(&text_view)
            .build(),
    );

    let status_lbl = gtk4::Label::new(Some(tr(
        zh,
        "提示：导入前可先点击「预演校验」检查语法与变更统计，应用前会自动备份原配置。",
        "Tip: dry-run validate before importing; existing config is backed up automatically.",
    )));
    status_lbl.set_halign(gtk4::Align::Start);
    status_lbl.set_wrap(true);
    status_lbl.add_css_class("manis-caption");
    content.append(&status_lbl);

    content.append(&build_editor_action_bar(
        zh,
        &buffer,
        &status_lbl,
        &dialog,
        runtime,
        toast_overlay,
        on_state_changed,
    ));

    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));
    dialog.present(Some(parent));
}

fn build_editor_action_bar(
    zh: bool,
    buffer: &gtk4::TextBuffer,
    status_lbl: &gtk4::Label,
    dialog: &adw::Dialog,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) -> gtk4::Box {
    let btn_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    btn_row.set_halign(gtk4::Align::End);

    let copy_btn = gtk4::Button::with_label(tr(zh, "复制全部", "Copy All"));
    copy_btn.add_css_class("manis-secondary-btn");
    {
        let buf = buffer.clone();
        let toast = toast_overlay.clone();
        copy_btn.connect_clicked(move |b| {
            let text = buf
                .text(&buf.start_iter(), &buf.end_iter(), false)
                .to_string();
            b.clipboard().set_text(&text);
            toast.add_toast(crate::views::make_toast(tr(
                zh,
                "已复制便携配置到剪贴板",
                "Copied portable config to clipboard",
            )));
        });
    }

    let paste_btn = gtk4::Button::with_label(tr(zh, "从剪贴板粘贴", "Paste"));
    paste_btn.add_css_class("manis-secondary-btn");
    {
        let buf = buffer.clone();
        let status = status_lbl.clone();
        paste_btn.connect_clicked(move |b| {
            let buf_c = buf.clone();
            let status_c = status.clone();
            b.clipboard()
                .read_text_async(gtk4::gio::Cancellable::NONE, move |res| {
                    if let Ok(Some(text)) = res {
                        buf_c.set_text(&text);
                        status_c.set_text(tr(
                            zh,
                            "已粘贴剪贴板内容，请点击「预演校验」确认格式。",
                            "Pasted from clipboard. Run Dry-Run Validate to inspect changes.",
                        ));
                    }
                });
        });
    }

    btn_row.append(&copy_btn);
    btn_row.append(&paste_btn);
    append_editor_validate_and_apply_btns(
        &btn_row,
        zh,
        buffer,
        status_lbl,
        dialog,
        runtime,
        toast_overlay,
        on_state_changed,
    );
    btn_row
}

#[allow(clippy::too_many_arguments)]
fn append_editor_validate_and_apply_btns(
    btn_row: &gtk4::Box,
    zh: bool,
    buffer: &gtk4::TextBuffer,
    status_lbl: &gtk4::Label,
    dialog: &adw::Dialog,
    runtime: &Rc<RefCell<LinuxRuntime>>,
    toast_overlay: &adw::ToastOverlay,
    on_state_changed: &Rc<dyn Fn()>,
) {
    let validate_btn = gtk4::Button::with_label(tr(zh, "预演校验", "Dry-Run Validate"));
    validate_btn.add_css_class("manis-secondary-btn");
    {
        let buf = buffer.clone();
        let status = status_lbl.clone();
        let rt = Rc::clone(runtime);
        validate_btn.connect_clicked(move |_| {
            let text = buf
                .text(&buf.start_iter(), &buf.end_iter(), false)
                .to_string();
            let resp =
                rt.borrow()
                    .dispatch(ServiceCommand::Control(ControlRequest::ValidateConfig(
                        ValidateConfigParams { content: text },
                    )));
            if let Some(val) = resp
                .data
                .and_then(|v| serde_json::from_value::<ValidateConfigData>(v).ok())
            {
                if val.valid {
                    status.set_text(&format!(
                        "{}: {} {} · {} {} · {} {} · {} {}",
                        tr(zh, "校验通过", "Valid"),
                        val.subscriptions,
                        tr(zh, "订阅", "subs"),
                        val.policy_groups,
                        tr(zh, "策略组", "groups"),
                        val.rule_sources,
                        tr(zh, "远程规则源", "remote rules"),
                        val.manual_rules,
                        tr(zh, "手动规则", "manual rules"),
                    ));
                } else {
                    status.set_text(tr(zh, "配置格式校验未通过", "Invalid config"));
                }
            } else if let Some(err) = resp.error {
                status.set_text(&err.message);
            }
        });
    }

    let import_btn = gtk4::Button::with_label(tr(zh, "备份并应用", "Backup & Apply"));
    import_btn.add_css_class("manis-primary-btn");
    {
        let buf = buffer.clone();
        let status = status_lbl.clone();
        let rt = Rc::clone(runtime);
        let toast = toast_overlay.clone();
        let cb = Rc::clone(on_state_changed);
        let dlg = dialog.clone();
        import_btn.connect_clicked(move |_| {
            let text = buf
                .text(&buf.start_iter(), &buf.end_iter(), false)
                .to_string();
            let resp = rt
                .borrow()
                .dispatch(ServiceCommand::ImportPortableConfig { content: text });
            if resp.ok {
                toast.add_toast(crate::views::make_toast(tr(
                    zh,
                    "便携配置已备份并应用",
                    "Portable config backed up & applied",
                )));
                cb();
                dlg.close();
            } else if let Some(err) = resp.error {
                status.set_text(&err.message);
            }
        });
    }

    btn_row.append(&validate_btn);
    btn_row.append(&import_btn);
}
