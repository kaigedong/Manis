use std::time::{Duration, Instant};

use gpui::Context;
use manis_core::PrimaryWorkspace;
use manis_profile::{
    MAX_TAILSCALE_SUBNETS, SecretAuthKey, TAILSCALE_IPV4_CIDR, TAILSCALE_IPV6_CIDR,
    normalize_ip_cidr, normalize_tailscale_control_url, normalize_tailscale_exit_node,
    normalize_tailscale_hostname,
};

use super::{
    TAILSCALE_PROBE_DEADLINE, TAILSCALE_PROBE_MAX_ATTEMPTS, TailscaleEditorPhase, TailscaleTab,
    TailscaleValidationError,
};
use crate::{
    app::{
        ControllerState, ManisApp, SourceMutation, SubscriptionStoreError,
        activity::ActivityWorkspaceTab, mutate_saved_sources,
    },
    localization::copy,
    mihomo::{self, StoredTailscaleConfig, TailscaleConnectionPhase},
    subscription_input::SubscriptionTextInput,
};

const fn tailscale_probe_retry_delay(attempt_index: u8) -> Duration {
    match attempt_index {
        0 => Duration::from_secs(1),
        1 => Duration::from_secs(2),
        2 => Duration::from_secs(3),
        _ => Duration::from_secs(5),
    }
}

impl ManisApp {
    pub(super) fn toggle_tailscale_enabled(&mut self, next_enabled: bool, cx: &mut Context<Self>) {
        if self.tailscale.editor.is_busy() || self.configuration_transfer.active {
            return;
        }
        if next_enabled {
            let typed_auth_key = self
                .tailscale
                .editor
                .inputs
                .as_ref()
                .is_some_and(|inputs| !inputs.auth_key.read(cx).value().trim().is_empty());
            if self.tailscale.config.auth_key.is_none()
                && self.tailscale.config.is_empty_default()
                && !typed_auth_key
            {
                self.tailscale.editor.active_tab = Some(TailscaleTab::Settings);
                self.tailscale.editor.error =
                    Some(TailscaleValidationError::AuthKeyRequiredForFirstEnable);
                cx.notify();
                return;
            }
            if typed_auth_key {
                self.save_tailscale_settings(cx);
                return;
            }
        }
        let mut next = self.tailscale.config.clone();
        next.enabled = next_enabled;
        self.commit_tailscale_config(next, Some(next_enabled), cx);
    }

    pub(super) fn open_tailscale_activity(&mut self, cx: &mut Context<Self>) {
        self.activity.tab = ActivityWorkspaceTab::Live;
        if let Some(input) = self.inputs.activity_search.clone() {
            input.update(cx, |input, cx| {
                input.set_value_without_event("Tailscale", cx);
            });
        }
        self.open_primary_workspace(PrimaryWorkspace::Activity, cx);
    }

    pub(super) fn open_tailscale_logs(&mut self, cx: &mut Context<Self>) {
        if let Some(input) = self.inputs.logs_search.clone() {
            input.update(cx, |input, cx| {
                input.set_value_without_event("[Tailscale]", cx);
            });
        }
        self.open_primary_workspace(PrimaryWorkspace::Logs, cx);
    }

    pub(super) fn add_tailscale_subnet_from_input(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self
            .tailscale
            .editor
            .inputs
            .as_ref()
            .map(|inputs| inputs.subnet.clone())
        else {
            return;
        };
        let raw = input.read(cx).value().trim().to_owned();
        if raw.is_empty() {
            return;
        }
        let Ok(normalized) = normalize_ip_cidr(&raw) else {
            self.tailscale.editor.error = Some(TailscaleValidationError::InvalidCidr);
            cx.notify();
            return;
        };
        if normalized == TAILSCALE_IPV4_CIDR
            || normalized == TAILSCALE_IPV6_CIDR
            || self.tailscale.editor.draft_subnets.contains(&normalized)
        {
            self.tailscale.editor.error = Some(TailscaleValidationError::DuplicateCidr);
            cx.notify();
            return;
        }
        if self.tailscale.editor.draft_subnets.len() >= MAX_TAILSCALE_SUBNETS {
            self.tailscale.editor.error = Some(TailscaleValidationError::TooManySubnets);
            cx.notify();
            return;
        }
        self.tailscale.editor.draft_subnets.push(normalized);
        self.tailscale.editor.error = None;
        input.update(cx, SubscriptionTextInput::clear_without_event);
        cx.notify();
    }

    fn collect_tailscale_draft(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Result<StoredTailscaleConfig, TailscaleValidationError> {
        if let Some(subnet_input) = self
            .tailscale
            .editor
            .inputs
            .as_ref()
            .map(|inputs| inputs.subnet.clone())
            && !subnet_input.read(cx).value().trim().is_empty()
        {
            self.add_tailscale_subnet_from_input(cx);
            if let Some(error) = self.tailscale.editor.error {
                return Err(error);
            }
        }

        let (auth_key_raw, hostname_raw, exit_node_raw, control_url_raw) = self
            .tailscale
            .editor
            .inputs
            .as_ref()
            .map(|inputs| {
                (
                    inputs.auth_key.read(cx).value().trim().to_owned(),
                    inputs.hostname.read(cx).value().trim().to_owned(),
                    inputs.exit_node.read(cx).value().trim().to_owned(),
                    inputs.control_url.read(cx).value().trim().to_owned(),
                )
            })
            .unwrap_or_default();

        let auth_key = if auth_key_raw.is_empty() {
            self.tailscale.config.auth_key.clone()
        } else {
            let Ok(key) = SecretAuthKey::parse(&auth_key_raw) else {
                return Err(TailscaleValidationError::InvalidAuthKey);
            };
            Some(key)
        };

        let hostname = if hostname_raw.is_empty() {
            None
        } else {
            let Ok(value) = normalize_tailscale_hostname(Some(&hostname_raw)) else {
                return Err(TailscaleValidationError::InvalidHostname);
            };
            Some(value)
        };

        let Ok(exit_node) = normalize_tailscale_exit_node(Some(&exit_node_raw)) else {
            return Err(TailscaleValidationError::InvalidExitNode);
        };
        let Ok(control_url) = normalize_tailscale_control_url(Some(&control_url_raw)) else {
            return Err(TailscaleValidationError::InvalidControlUrl);
        };

        Ok(StoredTailscaleConfig {
            enabled: true,
            auth_key,
            hostname,
            control_url,
            subnet_cidrs: self.tailscale.editor.draft_subnets.clone(),
            exit_node,
        })
    }

    pub(super) fn save_tailscale_settings(&mut self, cx: &mut Context<Self>) {
        if self.tailscale.editor.is_busy() || self.configuration_transfer.active {
            return;
        }
        let next = match self.collect_tailscale_draft(cx) {
            Ok(config) => config,
            Err(error) => {
                self.tailscale.editor.error = Some(error);
                cx.notify();
                return;
            }
        };
        self.commit_tailscale_config(next, None, cx);
    }

    fn commit_tailscale_config(
        &mut self,
        next: StoredTailscaleConfig,
        toggled_to: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let language = self.language();
        let Some(store_dir) = self.subscription_store_dir.clone() else {
            language
                .localized(copy::configuration::TAILSCALE_STORE_UNAVAILABLE)
                .clone_into(&mut self.status);
            cx.notify();
            return;
        };

        self.tailscale.editor.phase = TailscaleEditorPhase::Busy;
        self.tailscale.editor.error = None;
        language
            .localized(copy::configuration::TAILSCALE_APPLYING)
            .clone_into(&mut self.status);

        let runtime = self.runtime.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let result = executor
                .spawn(async move {
                    mutate_saved_sources(&runtime, &store_dir, |store_dir| {
                        mihomo::save_tailscale_config_in(store_dir, &next)?;
                        mihomo::load_tailscale_config_in(store_dir)
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                this.finish_tailscale_save(result, toggled_to, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn finish_tailscale_save(
        &mut self,
        result: Result<SourceMutation<StoredTailscaleConfig>, SubscriptionStoreError>,
        toggled_to: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let language = self.language();
        self.tailscale.editor.phase = TailscaleEditorPhase::Idle;
        match result {
            Ok(SourceMutation::Committed {
                value: saved,
                apply,
            }) => {
                let enabled = saved.enabled;
                self.tailscale.config = saved.clone();
                self.tailscale.editor.sync_from_stored(&saved);
                if let Some(inputs) = self.tailscale.editor.inputs.as_ref() {
                    inputs
                        .auth_key
                        .update(cx, SubscriptionTextInput::clear_without_event);
                }
                self.tailscale.status.reset_for_config(enabled);
                apply.reconcile_proxy_mode(&mut self.proxy_mode);
                let headline = match toggled_to {
                    Some(true) => {
                        language.localized(copy::configuration::TAILSCALE_CONNECTED_TOAST)
                    }
                    Some(false) => {
                        language.localized(copy::configuration::TAILSCALE_DISABLED_TOAST)
                    }
                    None => language.localized(copy::configuration::TAILSCALE_SAVED),
                };
                self.status = format!("{headline}{}", apply.status_suffix(language));
                if enabled {
                    self.tailscale.editor.active_tab = Some(TailscaleTab::Info);
                    self.schedule_tailscale_status_probe(cx);
                }
            }
            Ok(SourceMutation::RollbackAttempted {
                apply,
                rollback_error,
            }) => {
                self.status = format!(
                    "{}{}",
                    language.localized(copy::configuration::TAILSCALE_SAVE_FAILED),
                    apply.status_suffix_after_rollback_attempt(language, rollback_error.as_ref())
                );
            }
            Err(_) => {
                language
                    .localized(copy::configuration::TAILSCALE_SAVE_FAILED)
                    .clone_into(&mut self.status);
            }
        }
        cx.notify();
    }

    pub(super) fn reset_tailscale_device_identity(&mut self, cx: &mut Context<Self>) {
        if self.tailscale.editor.is_busy() || self.configuration_transfer.active {
            return;
        }
        let language = self.language();
        let Some(store_dir) = self.subscription_store_dir.clone() else {
            language
                .localized(copy::configuration::TAILSCALE_STORE_UNAVAILABLE)
                .clone_into(&mut self.status);
            cx.notify();
            return;
        };

        self.tailscale.editor.phase = TailscaleEditorPhase::Busy;
        let runtime = self.runtime.clone();
        let enabled = self.tailscale.config.enabled;
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let result = executor
                .spawn(async move {
                    mihomo::reset_tailscale_device_state(&runtime)?;
                    if enabled {
                        runtime
                            .apply_saved_sources(&store_dir)
                            .map_err(|error| error.to_string())?;
                    }
                    Ok::<(), String>(())
                })
                .await;
            this.update(cx, |this, cx| {
                this.tailscale.editor.phase = TailscaleEditorPhase::Idle;
                match result {
                    Ok(()) => {
                        this.tailscale
                            .status
                            .reset_for_config(this.tailscale.config.enabled);
                        this.language()
                            .localized(copy::configuration::TAILSCALE_RESET_SUCCEEDED)
                            .clone_into(&mut this.status);
                        if this.tailscale.config.enabled {
                            this.tailscale.editor.active_tab = Some(TailscaleTab::Info);
                            this.schedule_tailscale_status_probe(cx);
                        }
                    }
                    Err(error) => {
                        this.tailscale.status.phase = TailscaleConnectionPhase::Error;
                        this.tailscale.status.detail = Some(error);
                        this.language()
                            .localized(copy::configuration::TAILSCALE_RESET_FAILED)
                            .clone_into(&mut this.status);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(in crate::app) fn maybe_probe_tailscale_status(&mut self, cx: &mut Context<Self>) {
        if self.tailscale.config.enabled && !self.tailscale.editor.probing {
            if matches!(
                self.tailscale.status.phase,
                TailscaleConnectionPhase::NeedsAuth | TailscaleConnectionPhase::Error
            ) {
                self.tailscale.status.reset_for_config(true);
            }
            self.schedule_tailscale_status_probe(cx);
        }
    }

    pub(in crate::app) fn schedule_tailscale_status_probe(&mut self, cx: &mut Context<Self>) {
        if !self.tailscale.config.enabled
            || self.runtime.is_fixture()
            || !matches!(self.controller, ControllerState::Connected { .. })
        {
            return;
        }
        self.tailscale.probe_generation = self.tailscale.probe_generation.wrapping_add(1);
        let generation = self.tailscale.probe_generation;
        self.tailscale.editor.probing = true;
        self.spawn_tailscale_probe_attempt(
            generation,
            0,
            Instant::now() + TAILSCALE_PROBE_DEADLINE,
            cx,
        );
    }

    fn spawn_tailscale_probe_attempt(
        &self,
        generation: u64,
        attempt: u8,
        deadline: Instant,
        cx: &mut Context<Self>,
    ) {
        if attempt >= TAILSCALE_PROBE_MAX_ATTEMPTS {
            return;
        }
        let runtime = self.runtime.clone();
        let hostname = self.tailscale.config.effective_hostname();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let probe = executor
                .spawn(async move { mihomo::probe_tailscale_ip(&runtime, &hostname) })
                .await;
            let should_retry = this
                .update(cx, |this, cx| {
                    if generation != this.tailscale.probe_generation
                        || !this.tailscale.config.enabled
                    {
                        this.tailscale.editor.probing = false;
                        return false;
                    }
                    if let Ok(Some(ip)) = probe {
                        if let Ok(parsed) = ip.parse() {
                            this.tailscale.status.apply_dns_probe(&[parsed]);
                        }
                        this.tailscale.editor.probing = false;
                        cx.notify();
                        false
                    } else {
                        let terminal = matches!(
                            this.tailscale.status.phase,
                            TailscaleConnectionPhase::NeedsAuth | TailscaleConnectionPhase::Error
                        );
                        let exhausted = attempt + 1 >= TAILSCALE_PROBE_MAX_ATTEMPTS
                            || Instant::now() >= deadline;
                        if terminal {
                            this.tailscale.editor.probing = false;
                            cx.notify();
                            false
                        } else if exhausted {
                            this.tailscale.status.mark_probe_timed_out();
                            this.tailscale.editor.probing = false;
                            cx.notify();
                            false
                        } else {
                            if this.tailscale.status.mark_probe_retrying() {
                                cx.notify();
                            }
                            true
                        }
                    }
                })
                .unwrap_or(false);
            if should_retry {
                cx.background_executor()
                    .timer(tailscale_probe_retry_delay(attempt))
                    .await;
                this.update(cx, |this, cx| {
                    if generation == this.tailscale.probe_generation
                        && this.tailscale.config.enabled
                    {
                        this.spawn_tailscale_probe_attempt(generation, attempt + 1, deadline, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }
}
