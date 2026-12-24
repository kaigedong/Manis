use super::{Path, SecretUrl, SubscriptionStoreError, require_clean_absolute_store};

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
#[cfg(any(test, feature = "snapshot-fixtures"))]
pub fn save_imported_subscription_in(
    directory: &Path,
    input: &str,
) -> Result<SecretUrl, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    let source =
        SecretUrl::parse_subscription(input).map_err(|_| SubscriptionStoreError::InvalidSource)?;
    let id = "source-1".to_owned();
    let name = source
        .subscription_name()
        .unwrap_or_else(|| "Subscription".to_owned());
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            doc.subscriptions = vec![crate::config_jsonc::SubscriptionRecord {
                id,
                name,
                url: input.trim().to_owned(),
                enabled: true,
                refresh: Some(super::RemoteSourceRefreshInterval::Manual.key().to_owned()),
                proxy_dns: Vec::new(),
                custom_proxy_dns: false,
            }];
            Ok(())
        },
    )?;
    Ok(source)
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
pub fn load_imported_subscription_in(
    directory: &Path,
) -> Result<Option<SecretUrl>, SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    Ok(super::load_subscription_sources_in(directory)?
        .into_iter()
        .next()
        .map(|stored| stored.source))
}

/// # Errors
///
/// Returns an error if validation, runtime I/O, or persistence fails.
#[cfg(any(test, feature = "snapshot-fixtures"))]
pub fn remove_imported_subscription_in(directory: &Path) -> Result<(), SubscriptionStoreError> {
    require_clean_absolute_store(directory)?;
    crate::config_jsonc::update(
        directory,
        |_| SubscriptionStoreError::StoreUnavailable,
        |doc| {
            doc.subscriptions.clear();
            Ok(())
        },
    )
}
