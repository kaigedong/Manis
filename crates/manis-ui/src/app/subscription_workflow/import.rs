use gpui::AppContext as _;

use super::{
    Context, ImportSubscriptionError, ImportedSubscription, ImportedSubscriptionState,
    LoadedProvider, ManisApp, SourceKind, SourceLoadOutcome, SourceMutation, StoredSubscription,
    SubscriptionFeedback, SubscriptionImportRequest, SubscriptionImportResult,
    SubscriptionStoreError, SubscriptionTextInput, UiEvent, copy, mihomo, mutate_saved_sources,
    trace_ui,
};

impl ManisApp {
    pub(in crate::app) fn import_remote_subscription(
        &mut self,
        request: SubscriptionImportRequest,
        cx: &mut Context<Self>,
    ) {
        if self.is_editing_subscription_busy(request.editing_id.as_deref()) {
            self.proxy_source_editor.error =
                Some(self.language().localized(copy::backup::BUSY).to_owned());
            cx.notify();
            return;
        }
        let SubscriptionImportRequest {
            input,
            name,
            refresh_interval,
            enabled,
            editing_id,
            kind,
            dialog_window,
        } = request;
        let language = self.language();
        let Some(store_dir) = self.subscription_store_dir.clone() else {
            let message = language
                .localized(copy::app::THE_SUBSCRIPTION_STORAGE_LOCATION_IS_UNAVAILABLE)
                .to_owned();
            self.record_subscription_import_error(
                SubscriptionFeedback::StoreFailed(SubscriptionStoreError::DataDirectoryUnavailable),
                message,
            );
            cx.notify();
            return;
        };
        self.proxy_source_editor.import_generation =
            self.proxy_source_editor.import_generation.wrapping_add(1);
        let generation = self.proxy_source_editor.import_generation;
        self.proxy_source_editor.feedback = SubscriptionFeedback::Importing(kind);
        self.proxy_source_editor.error = None;
        language
            .localized(copy::app::VALIDATING_NODES_AND_IMPORTING_SUBSCRIPTION)
            .clone_into(&mut self.status);
        trace_ui(UiEvent::SourceImportStarted);
        self.set_proxy_source_inputs_enabled(false, cx);

        let executor = cx.background_executor().clone();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let result = executor
                .spawn(async move {
                    let mutation = mutate_saved_sources(&runtime, &store_dir, |store_dir| {
                        if let Some(id) = editing_id.as_deref() {
                            mihomo::update_subscription_source_in(
                                store_dir,
                                id,
                                &input,
                                &name,
                                refresh_interval,
                                enabled,
                            )
                        } else {
                            mihomo::save_subscription_source_with_options_in(
                                store_dir,
                                &input,
                                &name,
                                refresh_interval,
                                enabled,
                            )
                        }
                    })
                    .map_err(ImportSubscriptionError::Store)?;
                    Ok::<_, ImportSubscriptionError>(SourceLoadOutcome {
                        providers: Vec::new(),
                        mutation,
                    })
                })
                .await;
            let close = this
                .update(cx, |this, cx| {
                    this.finish_subscription_import(generation, kind, result, cx)
                })
                .unwrap_or(false);
            if close && let Some(dialog_window) = dialog_window {
                let _ = cx.update_window(dialog_window, |_, window, cx| {
                    crate::app::windows::close_host(window, cx);
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub(in crate::app) fn finish_subscription_import(
        &mut self,
        generation: u64,
        kind: SourceKind,
        result: SubscriptionImportResult,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.proxy_source_editor.import_generation != generation {
            return false;
        }
        self.set_proxy_source_inputs_enabled(true, cx);
        let language = self.language();
        let committed = match result {
            Ok(SourceLoadOutcome {
                providers,
                mutation:
                    SourceMutation::Committed {
                        value: subscription,
                        apply,
                    },
            }) => {
                self.apply_committed_subscription_import(subscription, providers, &apply, kind, cx);
                true
            }
            Ok(SourceLoadOutcome {
                mutation:
                    SourceMutation::RollbackAttempted {
                        apply,
                        rollback_error,
                    },
                ..
            }) => {
                let message = format!(
                    "{}{}",
                    language.localized(copy::app::SUBSCRIPTION_SAVE_FAILED_TITLE),
                    apply.status_suffix_after_rollback_attempt(language, rollback_error.as_ref())
                );
                self.record_subscription_import_error(
                    SubscriptionFeedback::StoreFailed(SubscriptionStoreError::StoreUnavailable),
                    message,
                );
                false
            }
            Err(ImportSubscriptionError::Preview(error)) => {
                let message = format!(
                    "{}{}",
                    language.localized(copy::app::SUBSCRIPTION_IMPORT_FAILED),
                    copy::configuration::subscription_preview_error(language, error)
                );
                self.record_subscription_import_error(
                    SubscriptionFeedback::PreviewFailed(error),
                    message,
                );
                false
            }
            Err(ImportSubscriptionError::Store(error)) => {
                let message = format!(
                    "{}{}",
                    language.localized(copy::app::SUBSCRIPTION_SAVE_FAILED_PREFIX),
                    copy::configuration::subscription_store_error(language, error)
                );
                self.record_subscription_import_error(
                    SubscriptionFeedback::StoreFailed(error),
                    message,
                );
                false
            }
        };
        cx.notify();
        committed
    }

    fn set_proxy_source_inputs_enabled(&self, enabled: bool, cx: &mut Context<Self>) {
        if let Some(input) = self.proxy_source_editor.input.as_ref() {
            input.update(cx, |input, cx| input.set_enabled(enabled, cx));
        }
        if let Some(input) = self.proxy_source_editor.name_input.as_ref() {
            input.update(cx, |input, cx| input.set_enabled(enabled, cx));
        }
    }

    fn record_subscription_import_error(
        &mut self,
        feedback: SubscriptionFeedback,
        message: String,
    ) {
        self.proxy_source_editor.feedback = feedback;
        self.proxy_source_editor.error = Some(message.clone());
        self.status = message;
        trace_ui(UiEvent::SourceImportFailed);
    }

    fn apply_committed_subscription_import(
        &mut self,
        subscription: StoredSubscription,
        providers: Vec<LoadedProvider>,
        apply: &crate::app::SourceRuntimeApply,
        kind: SourceKind,
        cx: &mut Context<Self>,
    ) {
        let language = self.language();
        let subscription_id = subscription.id.clone();
        let previous = self
            .imported_subscriptions
            .iter()
            .find(|existing| existing.id == subscription.id);
        let url_changed_or_new =
            previous.is_none_or(|existing| existing.source != subscription.source);
        let preserved_providers = if url_changed_or_new {
            providers
        } else {
            previous
                .map(|existing| existing.providers.clone())
                .unwrap_or_default()
        };
        let should_refresh =
            subscription.enabled && (url_changed_or_new || preserved_providers.is_empty());
        let node_count: usize = preserved_providers
            .iter()
            .map(|provider| provider.nodes.len())
            .sum();
        let provider_count = preserved_providers.len();
        self.subscription_action_generation = self.subscription_action_generation.wrapping_add(1);
        self.merge_imported_subscription(
            subscription,
            &preserved_providers,
            self.subscription_action_generation,
            kind,
        );
        if should_refresh
            && let Some(entry) = self
                .imported_subscriptions
                .iter_mut()
                .find(|entry| entry.id == subscription_id)
        {
            entry.state = ImportedSubscriptionState::Pending(kind);
        }
        if !preserved_providers.is_empty() {
            self.subscription_preview_providers = preserved_providers;
        }
        self.proxy_source_editor.feedback = SubscriptionFeedback::Idle;
        if let Some(input) = self.proxy_source_editor.input.as_ref() {
            input.update(cx, SubscriptionTextInput::clear_without_event);
        }
        if let Some(input) = self.proxy_source_editor.name_input.as_ref() {
            input.update(cx, SubscriptionTextInput::clear_without_event);
        }
        self.configuration_add_section = None;
        self.proxy_source_editor.target.reset();
        self.proxy_source_editor.error = None;
        apply.reconcile_proxy_mode(&mut self.proxy_mode);
        self.status = copy::app::subscription_imported(
            language,
            self.imported_subscriptions.len(),
            provider_count,
            node_count,
            &apply.status_suffix(language),
        );
        trace_ui(UiEvent::SourceImportSucceeded);
        if should_refresh {
            self.refresh_imported_subscription(subscription_id, cx);
        }
    }

    pub(in crate::app) fn merge_imported_subscription(
        &mut self,
        subscription: StoredSubscription,
        providers: &[LoadedProvider],
        generation: u64,
        kind: SourceKind,
    ) {
        if let Some(existing) = self
            .imported_subscriptions
            .iter_mut()
            .find(|existing| existing.id == subscription.id)
        {
            existing.name.clone_from(&subscription.name);
            existing.source = subscription.source;
            existing.enabled = subscription.enabled;
            existing.state = if subscription.enabled {
                ImportedSubscriptionState::Ready(kind)
            } else {
                ImportedSubscriptionState::None
            };
            existing.providers = providers.to_vec();
            existing.generation = generation;
            existing.refresh_interval = subscription.refresh_interval;
            existing.last_successful_update_unix_secs =
                subscription.last_successful_update_unix_secs;
            existing.proxy_server_nameservers = subscription.proxy_server_nameservers;
            return;
        }
        self.imported_subscriptions.push(ImportedSubscription {
            id: subscription.id,
            name: subscription.name,
            source: subscription.source,
            enabled: subscription.enabled,
            state: if subscription.enabled {
                ImportedSubscriptionState::Ready(kind)
            } else {
                ImportedSubscriptionState::None
            },
            providers: providers.to_vec(),
            generation,
            refresh_interval: subscription.refresh_interval,
            last_successful_update_unix_secs: subscription.last_successful_update_unix_secs,
            proxy_server_nameservers: subscription.proxy_server_nameservers,
        });
    }
}
