mod dialog;
mod form;
use gpui::AppContext as _;
use gpui_component::WindowExt as _;

use super::{
    ActionRole, AnyElement, Button, Context, ControlSize, Dialog, Disableable, Div, FluentBuilder,
    Focusable, InteractiveElement, IntoElement, Language, LogLevel, MAX_MANUAL_RULE_INPUT_BYTES,
    ManisApp, ManualRulePopover, ManualRulePrefill, Message, ParentElement, Radius, RuleRowScope,
    Space, Stateful, Styled, SubscriptionTextInput, TextInputSpec, TextRole, Theme, Window,
    WindowSizeClass, copy, dialog_footer_surface, dialog_header_surface, div, field_label,
    manual_rule_error_label, manual_rule_kind_detail, manual_rule_placeholder, px, record_event,
    style_action_button, surface_dialog,
};
impl ManisApp {
    pub(in crate::app) fn open_manual_rule_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::app::windows::activate(
            cx.entity().entity_id(),
            crate::app::windows::AuxiliaryKind::ManualRule,
            cx,
        ) {
            return;
        }
        if self.manual_rule_editor.state.is_open() {
            if let Some(condition) = self.manual_rule_editor.conditions.first() {
                condition.input.focus_handle(cx).focus(window, cx);
            }
            return;
        }
        self.begin_manual_rule_creation(cx);
        self.manual_rule_editor.scope = RuleRowScope::Manual;
        self.open_manual_rule_dialog(window, cx);
    }

    /// Resets the editor to a fresh rule. Callers open the dialog themselves so they can prefill
    /// the conditions and target first.
    fn begin_manual_rule_creation(&mut self, cx: &mut Context<Self>) {
        self.manual_rule_editor.state = crate::app::ManualRuleEditorState::Creating;
        self.manual_rule_editor.popover = None;
        self.manual_rule_editor.error = None;
        self.manual_rule_editor.prefills.clear();
        self.manual_rule_editor.insert = crate::app::ManualRuleInsert::Append;
        self.manual_rule_editor.condition_count = 1;
        for condition in &self.manual_rule_editor.conditions {
            condition
                .input
                .update(cx, SubscriptionTextInput::clear_without_event);
        }
        for (index, condition) in self.manual_rule_editor.conditions.iter_mut().enumerate() {
            condition.kind = if index == 1 {
                crate::manual_rule::ManualRuleKind::DstPort
            } else {
                crate::manual_rule::ManualRuleKind::default()
            };
        }
        if let Some(target) = self.manual_rule_targets().first() {
            self.manual_rule_editor.target.clone_from(target);
        }
    }

    /// Opens the rule editor with a connection's host and current policy already filled in, so a
    /// row in the activity list can be routed somewhere else without retyping the domain. The
    /// prefills are the process name and path the same connection carries, offered as chips.
    pub(in crate::app) fn open_manual_rule_editor_for_connection(
        &mut self,
        kind: crate::manual_rule::ManualRuleKind,
        value: String,
        target: Option<String>,
        prefills: Vec<ManualRulePrefill>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::app::windows::activate(
            cx.entity().entity_id(),
            crate::app::windows::AuxiliaryKind::ManualRule,
            cx,
        ) {
            return;
        }
        if self.manual_rule_editor.state.is_open() {
            return;
        }
        self.begin_manual_rule_creation(cx);
        self.manual_rule_editor.prefills = prefills;
        let theme = self.theme();
        self.ensure_manual_rule_input(theme, window, cx);
        if let Some(condition) = self.manual_rule_editor.conditions.first_mut() {
            condition.kind = kind;
            condition.input.update(cx, |input, cx| {
                input.set_value_without_event(value, cx);
            });
        }
        let targets = self.manual_rule_targets();
        if let Some(target) = target.filter(|target| targets.iter().any(|item| item == target)) {
            self.manual_rule_editor.target = target;
        }
        self.manual_rule_editor.insert = crate::app::ManualRuleInsert::Prepend;
        self.manual_rule_editor.scope = RuleRowScope::Manual;
        self.open_manual_rule_dialog(window, cx);
    }

    /// Opens the editor for a new rule inside a local group.
    pub(in crate::app) fn open_local_rule_editor_for_create(
        &mut self,
        group_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::app::windows::activate(
            cx.entity().entity_id(),
            crate::app::windows::AuxiliaryKind::ManualRule,
            cx,
        ) {
            return;
        }
        if self.manual_rule_editor.state.is_open()
            || self.local_rule_groups.get(group_index).is_none()
        {
            return;
        }
        self.begin_manual_rule_creation(cx);
        self.manual_rule_editor.scope = RuleRowScope::Local(group_index);
        self.manual_rule_editor.insert = crate::app::ManualRuleInsert::Append;
        self.open_manual_rule_dialog(window, cx);
    }

    pub(in crate::app) fn open_rule_editor_for_edit(
        &mut self,
        scope: RuleRowScope,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::app::windows::activate(
            cx.entity().entity_id(),
            crate::app::windows::AuxiliaryKind::ManualRule,
            cx,
        ) {
            return;
        }
        if self.manual_rule_editor.state.is_open() {
            return;
        }
        let Some(rule) = self.rule_list(scope).get(index).cloned() else {
            return;
        };
        self.manual_rule_editor.scope = scope;
        self.manual_rule_editor.state = crate::app::ManualRuleEditorState::Editing(index);
        self.manual_rule_editor.popover = None;
        self.manual_rule_editor.error = None;
        let theme = self.theme();
        self.ensure_manual_rule_input(theme, window, cx);
        self.manual_rule_editor.condition_count = if rule.is_final() {
            1
        } else {
            rule.conditions().len()
        };
        for (condition_index, editor) in self.manual_rule_editor.conditions.iter_mut().enumerate() {
            if rule.is_final() && condition_index == 0 {
                editor.kind = crate::manual_rule::ManualRuleKind::Final;
                editor
                    .input
                    .update(cx, SubscriptionTextInput::clear_without_event);
            } else if let Some(condition) = rule.conditions().get(condition_index) {
                editor.kind = condition.kind();
                editor.input.update(cx, |input, cx| {
                    input.set_value_without_event(condition.parameter().to_owned(), cx);
                });
            } else {
                editor
                    .input
                    .update(cx, SubscriptionTextInput::clear_without_event);
            }
        }
        if scope == RuleRowScope::Manual {
            let targets = self.manual_rule_targets();
            self.manual_rule_editor.target = if targets.iter().any(|target| target == rule.target())
            {
                rule.target().to_owned()
            } else if rule.target() == "Proxy" {
                self.managed_policies
                    .groups
                    .first()
                    .map_or_else(|| "DIRECT".to_owned(), |group| group.name.clone())
            } else {
                targets
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "DIRECT".to_owned())
            };
        }
        self.open_manual_rule_dialog(window, cx);
    }

    /// The rule list a scope points at; a stale group index yields no rules.
    pub(in crate::app) fn rule_list(
        &self,
        scope: RuleRowScope,
    ) -> &[crate::manual_rule::ManualRule] {
        const EMPTY: &[crate::manual_rule::ManualRule] = &[];
        match scope {
            RuleRowScope::Manual => &self.manual_rules,
            RuleRowScope::Local(index) => self
                .local_rule_groups
                .get(index)
                .map_or(EMPTY, |group| group.rules.as_slice()),
        }
    }

    fn rule_list_mut(
        &mut self,
        scope: RuleRowScope,
    ) -> Option<&mut Vec<crate::manual_rule::ManualRule>> {
        match scope {
            RuleRowScope::Manual => Some(&mut self.manual_rules),
            RuleRowScope::Local(index) => self
                .local_rule_groups
                .get_mut(index)
                .map(|group| &mut group.rules),
        }
    }

    /// The policy a new rule in this scope will use; a local group pins its own target.
    pub(in crate::app) fn rule_editor_target(&self) -> String {
        match self.manual_rule_editor.scope {
            RuleRowScope::Manual => self.manual_rule_editor.target.clone(),
            RuleRowScope::Local(index) => self.local_rule_groups.get(index).map_or_else(
                || "DIRECT".to_owned(),
                |group| group.target_policy.as_str().to_owned(),
            ),
        }
    }

    pub(in crate::app) fn rule_editor_group_name(&self) -> Option<String> {
        self.manual_rule_editor
            .scope
            .local_group()
            .and_then(|index| self.local_rule_groups.get(index))
            .map(|group| group.name.clone())
    }

    pub(in crate::app) fn open_manual_rule_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.runtime.is_fixture() {
            crate::app::windows::open(
                cx.entity(),
                crate::app::windows::AuxiliaryKind::ManualRule,
                cx,
            );
            return;
        }
        let app = cx.entity();
        window.open_dialog(cx, move |dialog, window, cx| {
            app.update(cx, |this, cx| {
                let width = window.viewport_size().width.as_f32();
                let size_class = WindowSizeClass::for_width(width);
                let theme = this.theme();
                this.ensure_manual_rule_input(theme, window, cx);
                this.manual_rule_editor_modal(
                    dialog,
                    theme,
                    this.language(),
                    size_class == WindowSizeClass::Compact,
                    window,
                    cx,
                )
            })
        });
        if let Some(condition) = self.manual_rule_editor.conditions.first() {
            condition.input.focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    pub(in crate::app) fn reset_manual_rule_editor_state(&mut self) {
        self.manual_rule_editor.insert = crate::app::ManualRuleInsert::Append;
        self.manual_rule_editor.state = crate::app::ManualRuleEditorState::Closed;
        self.manual_rule_editor.popover = None;
        self.manual_rule_editor.error = None;
        self.manual_rule_editor.prefills.clear();
        self.manual_rule_editor.scope = RuleRowScope::Manual;
    }

    pub(in crate::app) fn close_manual_rule_editor(&mut self, cx: &mut Context<Self>) {
        self.reset_manual_rule_editor_state();
        cx.notify();
    }

    pub(in crate::app) fn ensure_manual_rule_input(
        &mut self,
        theme: Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .manual_rule_targets()
            .contains(&self.manual_rule_editor.target)
        {
            self.manual_rule_editor.target = self.manual_rule_targets().remove(0);
        }
        if !self.manual_rule_editor.conditions.is_empty() {
            for condition in &self.manual_rule_editor.conditions {
                let placeholder = manual_rule_placeholder(condition.kind, self.language());
                condition.input.update(cx, |input, cx| {
                    input.set_theme(theme, self.dark, cx);
                    input.set_placeholder(placeholder, cx);
                });
            }
            return;
        }
        self.manual_rule_editor.conditions = (0..crate::manual_rule::MAX_CONDITIONS)
            .map(|index| {
                let kind = if index == 1 {
                    crate::manual_rule::ManualRuleKind::DstPort
                } else {
                    crate::manual_rule::ManualRuleKind::default()
                };
                let placeholder = manual_rule_placeholder(kind, self.language());
                let input = cx.new(|cx| {
                    SubscriptionTextInput::new_field(
                        TextInputSpec::new(
                            format!("manual-rule-parameter-{index}"),
                            placeholder,
                            MAX_MANUAL_RULE_INPUT_BYTES,
                            theme,
                            self.dark,
                        ),
                        window,
                        cx,
                    )
                });
                crate::app::ManualRuleConditionEditor { kind, input }
            })
            .collect();
        let Some(store_dir) = self.subscription_store_dir.as_ref() else {
            return;
        };
        match crate::manual_rule::load_manual_rules_in(store_dir) {
            Ok(rules) => {
                self.manual_rules = rules;
                self.sync_routing_rule_group_order();
            }
            Err(error) => {
                self.status = format!(
                    "{}{}",
                    self.language()
                        .localized(copy::configuration::COULD_NOT_READ_MANUAL_RULES),
                    copy::configuration::manual_rule_store_error(self.language(), error)
                );
            }
        }
        cx.notify();
    }

    pub(in crate::app) fn manual_rule_targets(&self) -> Vec<String> {
        let mut targets = self
            .managed_policies
            .groups
            .iter()
            .map(|group| group.name.clone())
            .collect::<Vec<_>>();
        targets.extend(["DIRECT".to_owned(), "REJECT".to_owned()]);
        targets
    }

    pub(in crate::app) fn set_manual_rule_kind(
        &mut self,
        condition_index: usize,
        kind: crate::manual_rule::ManualRuleKind,
        cx: &mut Context<Self>,
    ) {
        if !kind.supported_by(self.runtime.kind()) {
            self.manual_rule_editor.error =
                Some(crate::manual_rule::ManualRuleError::UnsupportedByKernel);
            self.manual_rule_editor.popover = None;
            cx.notify();
            return;
        }
        // FINAL is manual-only: a local group never decides unmatched traffic.
        if kind == crate::manual_rule::ManualRuleKind::Final
            && self.manual_rule_editor.scope != RuleRowScope::Manual
        {
            self.manual_rule_editor.error =
                Some(crate::manual_rule::ManualRuleError::FinalOnlyInManualList);
            self.manual_rule_editor.popover = None;
            cx.notify();
            return;
        }
        let Some(condition) = self.manual_rule_editor.conditions.get_mut(condition_index) else {
            return;
        };
        condition.kind = kind;
        if kind == crate::manual_rule::ManualRuleKind::Final {
            self.manual_rule_editor.condition_count = 1;
            for condition in &self.manual_rule_editor.conditions {
                condition
                    .input
                    .update(cx, SubscriptionTextInput::clear_without_event);
            }
        }
        self.manual_rule_editor.error = None;
        self.manual_rule_editor.popover = None;
        let placeholder = manual_rule_placeholder(kind, self.language());
        if let Some(condition) = self.manual_rule_editor.conditions.get(condition_index) {
            condition
                .input
                .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        }
        cx.notify();
    }

    /// Applies one offered value to the first condition. The kind goes first so the input keeps
    /// the placeholder and validation of the type it now holds; other conditions and the target
    /// stay as the user left them.
    pub(in crate::app) fn apply_manual_rule_prefill(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(prefill) = self.manual_rule_editor.prefills.get(index).cloned() else {
            return;
        };
        self.set_manual_rule_kind(0, prefill.kind, cx);
        let Some(condition) = self.manual_rule_editor.conditions.first() else {
            return;
        };
        if condition.kind != prefill.kind {
            return;
        }
        condition.input.update(cx, |input, cx| {
            input.set_value_without_event(prefill.value, cx);
        });
        cx.notify();
    }

    pub(in crate::app) fn add_manual_rule_condition(&mut self, cx: &mut Context<Self>) {
        if self.manual_rule_editor.condition_count >= crate::manual_rule::MAX_CONDITIONS
            || self
                .manual_rule_editor
                .conditions
                .first()
                .map(|condition| condition.kind)
                == Some(crate::manual_rule::ManualRuleKind::Final)
        {
            return;
        }
        let index = self.manual_rule_editor.condition_count;
        self.manual_rule_editor.condition_count += 1;
        self.manual_rule_editor.popover = None;
        self.manual_rule_editor.error = None;
        if let Some(condition) = self.manual_rule_editor.conditions.get(index) {
            condition
                .input
                .update(cx, SubscriptionTextInput::clear_without_event);
        }
        cx.notify();
    }

    pub(in crate::app) fn remove_manual_rule_condition(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if index == 0 || index >= self.manual_rule_editor.condition_count {
            return;
        }
        for current in index..self.manual_rule_editor.condition_count - 1 {
            let next_kind = self.manual_rule_editor.conditions[current + 1].kind;
            let value = self.manual_rule_editor.conditions[current + 1]
                .input
                .read(cx)
                .value()
                .to_owned();
            self.manual_rule_editor.conditions[current].kind = next_kind;
            self.manual_rule_editor.conditions[current]
                .input
                .update(cx, |input, cx| input.set_value_without_event(value, cx));
        }
        self.manual_rule_editor.condition_count -= 1;
        if let Some(condition) = self
            .manual_rule_editor
            .conditions
            .get(self.manual_rule_editor.condition_count)
        {
            condition
                .input
                .update(cx, SubscriptionTextInput::clear_without_event);
        }
        self.manual_rule_editor.popover = None;
        self.manual_rule_editor.error = None;
        cx.notify();
    }

    pub(in crate::app) fn apply_rule_edit(
        &mut self,
        scope: RuleRowScope,
        editing_index: Option<usize>,
        rule: crate::manual_rule::ManualRule,
    ) -> Result<(), crate::manual_rule::ManualRuleEditError> {
        let insert = self.manual_rule_editor.insert;
        let Some(rules) = self.rule_list_mut(scope) else {
            return Err(crate::manual_rule::ManualRuleEditError::Missing);
        };
        if let Some(index) = editing_index {
            crate::manual_rule::replace_manual_rule(rules, index, rule)?;
            return Ok(());
        }
        if rule.is_final() && rules.iter().any(crate::manual_rule::ManualRule::is_final) {
            return Err(crate::manual_rule::ManualRuleEditError::FinalAlreadyExists);
        }
        if rules.iter().any(|existing| existing.same_definition(&rule)) {
            return Err(crate::manual_rule::ManualRuleEditError::Duplicate);
        }
        match insert {
            crate::app::ManualRuleInsert::Prepend => rules.insert(0, rule),
            crate::app::ManualRuleInsert::Append => rules.push(rule),
        }
        Ok(())
    }

    pub(in crate::app) fn submit_manual_rule(&mut self, cx: &mut Context<Self>) -> bool {
        if self.configuration_transfer.active {
            return false;
        }
        if self.manual_rule_editor.state == crate::app::ManualRuleEditorState::Closed {
            return false;
        }
        if self.manual_rule_editor.conditions[..self.manual_rule_editor.condition_count]
            .iter()
            .any(|condition| !condition.kind.supported_by(self.runtime.kind()))
        {
            self.manual_rule_editor.error =
                Some(crate::manual_rule::ManualRuleError::UnsupportedByKernel);
            cx.notify();
            return false;
        }
        let conditions = self.manual_rule_editor.conditions
            [..self.manual_rule_editor.condition_count]
            .iter()
            .map(|condition| (condition.kind, condition.input.read(cx).value().to_owned()))
            .collect::<Vec<_>>();
        let condition_count = conditions.len();
        let scope = self.manual_rule_editor.scope;
        let target = self.rule_editor_target();
        let rule = match crate::manual_rule::ManualRule::parse_conditions(conditions, &target) {
            Ok(rule) => rule,
            Err(error) => {
                self.manual_rule_editor.error = Some(error);
                cx.notify();
                return false;
            }
        };
        if rule.is_final() && scope != RuleRowScope::Manual {
            self.manual_rule_editor.error =
                Some(crate::manual_rule::ManualRuleError::FinalOnlyInManualList);
            cx.notify();
            return false;
        }
        let editing_index = self.manual_rule_editor.state.editing_index();
        let previous = self.routing_rollback_snapshot();
        match self.apply_rule_edit(scope, editing_index, rule) {
            Ok(()) => {}
            Err(crate::manual_rule::ManualRuleEditError::Duplicate) => {
                self.manual_rule_editor.error =
                    Some(crate::manual_rule::ManualRuleError::Duplicate);
                cx.notify();
                return false;
            }
            Err(crate::manual_rule::ManualRuleEditError::FinalAlreadyExists) => {
                self.manual_rule_editor.error =
                    Some(crate::manual_rule::ManualRuleError::FinalAlreadyExists);
                cx.notify();
                return false;
            }
            Err(crate::manual_rule::ManualRuleEditError::Missing) => {
                self.reset_manual_rule_editor_state();
                cx.notify();
                return false;
            }
        }
        if scope == RuleRowScope::Manual
            && let Some(index) = self
                .manual_rules
                .iter()
                .position(crate::manual_rule::ManualRule::is_final)
        {
            let final_rule = self.manual_rules.remove(index);
            self.manual_rules.push(final_rule);
        }
        let completion = self
            .language()
            .localized(copy::configuration::MANUAL_RULES_UPDATED)
            .to_owned();
        if !self.persist_routing_rules(completion, previous, cx) {
            return false;
        }
        self.manual_rule_editor.error = None;
        self.reset_manual_rule_editor_state();
        record_event(
            LogLevel::Info,
            if editing_index.is_some() {
                "routing.manual_rule.updated"
            } else {
                "routing.manual_rule.added"
            },
            format!(
                "conditions={} target={target} total={}",
                condition_count,
                self.rule_list(scope).len()
            ),
        );
        true
    }

    pub(in crate::app) fn remove_rule(
        &mut self,
        scope: RuleRowScope,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        // A native editor leaves the list usable. Keep its index stable until
        // the draft is saved or cancelled; bring the draft back to the front.
        if self.manual_rule_editor.state.is_open() {
            crate::app::windows::activate(
                cx.entity().entity_id(),
                crate::app::windows::AuxiliaryKind::ManualRule,
                cx,
            );
            self.language()
                .localized(copy::configuration::FINISH_RULE_EDIT_FIRST)
                .clone_into(&mut self.status);
            cx.notify();
            return;
        }
        if self.configuration_transfer.active {
            return;
        }
        if index >= self.rule_list(scope).len() {
            return;
        }
        let previous = self.routing_rollback_snapshot();
        let Some(removed) = self.rule_list_mut(scope).map(|rules| rules.remove(index)) else {
            return;
        };
        let completion = self
            .language()
            .localized(copy::configuration::MANUAL_RULE_REMOVED)
            .to_owned();
        if !self.persist_routing_rules(completion, previous, cx) {
            return;
        }
        self.manual_rule_editor.error = None;
        record_event(
            LogLevel::Info,
            "routing.manual_rule.removed",
            format!(
                "conditions={} total={}",
                removed.conditions().len(),
                self.rule_list(scope).len()
            ),
        );
    }

    pub(in crate::app) fn set_rule_enabled(
        &mut self,
        scope: RuleRowScope,
        index: usize,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if self.configuration_transfer.active {
            return;
        }
        let previous = self.routing_rollback_snapshot();
        let Some(rule) = self
            .rule_list_mut(scope)
            .and_then(|rules| rules.get_mut(index))
        else {
            return;
        };
        if rule.is_enabled() == enabled {
            return;
        }
        rule.set_enabled(enabled);
        let completion = self
            .language()
            .localized(if enabled {
                copy::configuration::MANUAL_RULE_ENABLED
            } else {
                copy::configuration::MANUAL_RULE_DISABLED
            })
            .to_owned();
        if !self.persist_routing_rules(completion, previous, cx) {
            return;
        }
        record_event(
            LogLevel::Info,
            if enabled {
                "routing.manual_rule.enabled"
            } else {
                "routing.manual_rule.disabled"
            },
            format!("index={index} total={}", self.rule_list(scope).len()),
        );
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use gpui::AppContext as _;

    use super::{ManisApp, ManualRulePrefill};
    use crate::manual_rule::ManualRuleKind;

    fn with_fixture_app(
        cx: &mut gpui::TestAppContext,
        check: impl FnOnce(gpui::Entity<ManisApp>, &mut gpui::VisualTestContext),
    ) {
        cx.update(crate::init);
        cx.update(|cx| cx.set_reduce_motion(true));
        let mut app = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let entity = cx.new(|_| ManisApp::with_fixture_controller("http://127.0.0.1:9090"));
            app = Some(entity.clone());
            crate::root(entity, window, cx)
        });
        check(app.expect("fixture app"), cx);
    }

    fn process_prefills() -> Vec<ManualRulePrefill> {
        vec![
            ManualRulePrefill {
                kind: ManualRuleKind::ProcessName,
                value: "magpie".to_owned(),
            },
            ManualRulePrefill {
                kind: ManualRuleKind::ProcessPath,
                value: "/Applications/magpie.app/Contents/MacOS/magpie".to_owned(),
            },
        ]
    }

    fn open_for_connection(
        app: &mut ManisApp,
        prefills: Vec<ManualRulePrefill>,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<ManisApp>,
    ) {
        app.open_manual_rule_editor_for_connection(
            ManualRuleKind::HostSuffix,
            "cache11-lax2.steamcontent.com".to_owned(),
            Some("DIRECT".to_owned()),
            prefills,
            window,
            cx,
        );
    }

    /// Clicking the process path chip must reach the first condition and nothing else.
    #[gpui::test]
    fn a_prefill_fills_the_first_condition_and_leaves_the_rest_alone(
        cx: &mut gpui::TestAppContext,
    ) {
        with_fixture_app(cx, |app, cx| {
            cx.update(|window, cx| {
                app.update(cx, |app, cx| {
                    open_for_connection(app, process_prefills(), window, cx);
                    assert_eq!(app.manual_rule_editor.prefills.len(), 2);
                    app.apply_manual_rule_prefill(1, cx);
                    let first = app
                        .manual_rule_editor
                        .conditions
                        .first()
                        .expect("first condition");
                    assert_eq!(first.kind, ManualRuleKind::ProcessPath);
                    let second = app
                        .manual_rule_editor
                        .conditions
                        .get(1)
                        .expect("second condition");
                    assert_eq!(second.kind, ManualRuleKind::DstPort);
                    assert_eq!(second.input.read(cx).value(), "");
                    assert_eq!(app.manual_rule_editor.state.editing_index(), None);
                    assert_eq!(app.manual_rule_editor.target, "DIRECT");
                });
                window.draw(cx).clear(cx);
            });
            app.read_with(cx, |app, cx| {
                assert_eq!(
                    app.manual_rule_editor.conditions[0].input.read(cx).value(),
                    "/Applications/magpie.app/Contents/MacOS/magpie"
                );
            });
        });
    }

    /// Chips belong to the connection the editor was opened from; a plain new rule starts clean.
    #[gpui::test]
    fn opening_from_a_connection_offers_chips_and_plain_creation_clears_them(
        cx: &mut gpui::TestAppContext,
    ) {
        with_fixture_app(cx, |app, cx| {
            cx.update(|window, cx| {
                app.update(cx, |app, cx| {
                    open_for_connection(app, process_prefills(), window, cx);
                    assert_eq!(app.manual_rule_editor.prefills, process_prefills());
                });
                window.draw(cx).clear(cx);
            });
            for selector in ["manual-rule-prefill-0", "manual-rule-prefill-1"] {
                assert!(cx.debug_bounds(selector).is_some(), "{selector} renders");
            }
            cx.update(|window, cx| {
                app.update(cx, |app, cx| {
                    app.close_manual_rule_editor(cx);
                    assert!(app.manual_rule_editor.prefills.is_empty());
                    app.open_manual_rule_editor(window, cx);
                    assert!(app.manual_rule_editor.prefills.is_empty());
                });
                window.draw(cx).clear(cx);
            });
            assert!(cx.debug_bounds("manual-rule-prefill-0").is_none());
            app.read_with(cx, |app, _| {
                assert_eq!(
                    app.manual_rule_editor.state,
                    crate::app::ManualRuleEditorState::Creating
                );
            });
        });
    }
}
