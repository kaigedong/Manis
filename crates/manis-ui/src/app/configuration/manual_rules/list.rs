mod feedback;
mod groups;
mod reorder;
use crate::components::{StatusTone, status_badge};
use crate::theme::MONO_FAMILY;
pub(in crate::app) use reorder::{RuleGroupDrag, RuleGroupDragPlaceholder};

use super::{
    AnyElement, Button, ButtonVariant, ButtonVariants, Collapsible, Context, ContextMenuExt, Div,
    Entity, FluentBuilder, FontWeight, InteractiveElement, IntoElement, Language,
    MANUAL_RULES_EXPANSION_KEY, ManisApp, ManualRuleKeyboardAction, Message, ParentElement,
    PopupMenuItem, QxRuleImportFeedback, QxRuleKind, Radius, Role, RuleGroupRenderContext,
    RuleRowScope, Space, Stateful, StatefulInteractiveElement, Styled, TextRole, Theme, copy, div,
    empty_state, manual_rule_keyboard_action, mihomo, px, rule_group_is_open,
    rule_source_expansion_key, source_update_label,
};
#[derive(Clone, Copy)]
pub(in crate::app) struct ManualRuleRowSlot {
    pub(super) order: usize,
    pub(super) index: usize,
    pub(super) scope: RuleRowScope,
}

impl ManisApp {
    pub(in crate::app) fn manual_routing_rule_row(
        &self,
        slot: ManualRuleRowSlot,
        rule: &crate::manual_rule::ManualRule,
        theme: Theme,
        language: Language,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ManualRuleRowSlot {
            order,
            index,
            scope,
        } = slot;
        let enabled = rule.is_enabled();
        // A local group pins the target policy every rule in it uses.
        let target = match scope {
            RuleRowScope::Manual => self.effective_rule_target(rule.target(), language),
            RuleRowScope::Local(group_index) => self.effective_rule_target(
                self.local_rule_groups
                    .get(group_index)
                    .map_or("DIRECT", |group| group.target_policy.as_str()),
                language,
            ),
        };
        let row_id = match scope {
            RuleRowScope::Manual => format!("manual-routing-rule-{index}"),
            RuleRowScope::Local(group) => format!("local-routing-rule-{group}-{index}"),
        };
        let matchers = Self::manual_rule_matchers(rule, enabled, theme, language);
        let edit_label = copy::configuration::manual_rule_accessibility(language, order);
        let row = div()
            .id(row_id.clone())
            .debug_selector(move || row_id)
            .min_h(px(44.0))
            .px(Space::Md.px())
            .py(Space::Sm.px())
            .border_b_1()
            .border_color(theme.outline_subtle)
            .bg(if enabled {
                theme.surface_base
            } else {
                gpui::rgba(0x0000_0000)
            })
            .flex()
            .items_center()
            .gap(Space::Md.px())
            .hover(move |style| style.bg(theme.surface_low))
            .active(move |style| style.bg(theme.action_soft))
            .cursor_pointer()
            .role(Role::Button)
            .tab_stop(true)
            .focusable()
            .map(crate::components::primary_button_interaction)
            .aria_label(edit_label)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_rule_editor_for_edit(scope, index, window, cx);
            }))
            .on_key_down(cx.listener(move |this, event, window, cx| {
                let Some(action) = manual_rule_keyboard_action(event) else {
                    return;
                };
                cx.stop_propagation();
                match action {
                    ManualRuleKeyboardAction::Edit => {
                        this.open_rule_editor_for_edit(scope, index, window, cx);
                    }
                    ManualRuleKeyboardAction::Toggle => {
                        this.set_rule_enabled(scope, index, !enabled, cx);
                    }
                    ManualRuleKeyboardAction::Delete => {
                        this.remove_rule(scope, index, cx);
                    }
                }
            }))
            .child(
                div()
                    .w(px(42.0))
                    .flex_shrink_0()
                    .font_family(MONO_FAMILY)
                    .text_size(TextRole::Metadata.size())
                    .line_height(TextRole::Metadata.line_height())
                    .text_color(theme.text_tertiary)
                    .child(format!("#{order:03}")),
            )
            .child(matchers)
            .child(div().flex_shrink_0().child(status_badge(
                format!("→ {target}"),
                StatusTone::Route,
                theme,
            )))
            .when(!enabled, |row| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .px_2()
                        .py_1()
                        .rounded(Radius::Control.px())
                        .bg(theme.surface_chrome)
                        .text_size(TextRole::Metadata.size())
                        .line_height(TextRole::Metadata.line_height())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_tertiary)
                        .child(language.localized(copy::configuration::DISABLED)),
                )
            });
        Self::manual_rule_context_menu(row, scope, index, enabled, language, cx.entity())
    }

    pub(in crate::app) fn manual_rule_context_menu(
        row: Stateful<Div>,
        scope: RuleRowScope,
        index: usize,
        enabled: bool,
        language: Language,
        app: Entity<Self>,
    ) -> AnyElement {
        let toggle_label = if enabled {
            language.message(Message::Disable)
        } else {
            language.message(Message::Enable)
        };
        row.context_menu(move |menu, _, _| {
            let toggle_app = app.clone();
            let delete_app = app.clone();
            menu.item(PopupMenuItem::new(toggle_label).on_click(move |_, _, cx| {
                toggle_app.update(cx, |this, cx| {
                    this.set_rule_enabled(scope, index, !enabled, cx);
                });
            }))
            .separator()
            .item(
                PopupMenuItem::new(language.message(Message::Delete)).on_click(move |_, _, cx| {
                    delete_app.update(cx, |this, cx| {
                        this.remove_rule(scope, index, cx);
                    });
                }),
            )
        })
        .into_any_element()
    }

    pub(in crate::app) fn manual_rule_matchers(
        rule: &crate::manual_rule::ManualRule,
        enabled: bool,
        theme: Theme,
        language: Language,
    ) -> Div {
        let primary_text = if enabled {
            theme.text_primary
        } else {
            theme.text_tertiary
        };
        let secondary_text = if enabled {
            theme.text_secondary
        } else {
            theme.text_tertiary
        };
        if rule.is_final() {
            return div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .gap(Space::Sm.px())
                .child(
                    div()
                        .px(Space::Sm.px())
                        .py(Space::Xs.px())
                        .rounded(Radius::Control.px())
                        .bg(theme.surface_high)
                        .text_size(TextRole::Label.size())
                        .line_height(TextRole::Label.line_height())
                        .font_weight(TextRole::Label.weight())
                        .text_color(primary_text)
                        .child("FINAL"),
                )
                .child(
                    div()
                        .text_size(TextRole::Metadata.size())
                        .line_height(TextRole::Metadata.line_height())
                        .text_color(secondary_text)
                        .child(language.localized(copy::configuration::FALLBACK_ALWAYS_LAST)),
                );
        }
        let mut matchers = div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1();
        for (condition_index, condition) in rule.conditions().iter().enumerate() {
            if condition_index > 0 {
                matchers = matchers.child(
                    div()
                        .mx_1()
                        .text_size(TextRole::Metadata.size())
                        .line_height(TextRole::Metadata.line_height())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_tertiary)
                        .child(language.localized(copy::configuration::AND)),
                );
            }
            matchers = matchers.child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::Sm.px())
                    .px(Space::Sm.px())
                    .py(Space::Xs.px())
                    .rounded(Radius::Control.px())
                    .bg(theme.surface_high)
                    .child(
                        div()
                            .text_size(TextRole::Metadata.size())
                            .line_height(TextRole::Metadata.line_height())
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(secondary_text)
                            .child(condition.kind().display_label()),
                    )
                    .child(
                        div()
                            .font_family(MONO_FAMILY)
                            .text_size(TextRole::Data.size())
                            .line_height(TextRole::Data.line_height())
                            .text_color(primary_text)
                            .child(condition.parameter().to_owned()),
                    ),
            );
        }
        matchers
    }
}
